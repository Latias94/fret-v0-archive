use std::collections::VecDeque;
use std::path::Path;
use std::process::Command;

use fret_core::time::{Duration, Instant};

use super::contracts::DevNativeCommandArgs;
use super::live_code_latency::{PendingWatchProbe, ProbePoll, WatchProbeCoordinator};
use super::project::{NativeTargetKind, SelectedNativeTarget, resolve_native_target};
use super::resolve_bool_override;

mod build_watch;
mod checkpoint;
mod evidence;
mod recovery;
mod supervisor;

pub use build_watch::{
    NativeBuildFailure, NativeBuildFailureKind, NativeBuildOutcome, NativeBuildReady,
    NativeExecutableArtifact,
};
pub use checkpoint::{
    NATIVE_RESTART_ATTEMPT_ENV, NATIVE_RESTART_HANDOFF_PATH_ENV, NATIVE_RESTART_REQUEST_PATH_ENV,
    NATIVE_RESTART_SESSION_ID_ENV, NativeCheckpointArtifact, NativeCheckpointEvidence,
    NativeRecoveryHandoff, NativeRestartReason, NativeRestartRequest, NativeRestartResetClass,
    NativeShutdownDisposition,
};
pub use recovery::NativeChildHandoff;
pub use supervisor::{
    NativeFirstFrameCommit, NativeLaunchCommand, NativeRestartBudget, NativeRestartFailure,
    NativeRestartFailureKind, NativeRestartSuccess, NativeRestartSupervisor,
};

pub(crate) fn run_native_contract(args: DevNativeCommandArgs) -> Result<(), String> {
    let selected = resolve_native_target(
        args.manifest_path.as_deref(),
        args.package.as_deref(),
        args.bin.as_deref(),
        args.example.as_deref(),
    )?;
    let strict_runtime =
        resolve_bool_override(args.strict_runtime, args.no_strict_runtime).unwrap_or(true);
    let watch = resolve_bool_override(args.watch, args.no_watch).unwrap_or(false);
    let supervise = resolve_bool_override(args.supervise, args.no_supervise).unwrap_or(watch);
    let watch_poll_ms = Duration::from_millis(args.watch_poll_ms.unwrap_or(800));
    if args.watch_probe_dir.is_some() && (!watch || !supervise) {
        return Err("--watch-probe-dir requires supervised --watch mode".to_string());
    }
    let target_label = format!("{}::{}", selected.package_name, selected.target_name);

    eprintln!(
        "Starting native target `{}` ({})",
        target_label,
        selected.kind.cargo_flag().trim_start_matches('-')
    );

    let mut cmd = Command::new("cargo");
    cmd.current_dir(&selected.invocation_root)
        .arg(if watch { "build" } else { "run" })
        .arg("--manifest-path")
        .arg(&selected.manifest_path);

    if selected.needs_package_flag {
        cmd.args(["-p", &selected.package_name]);
    }

    if let Some(profile) = args.profile.as_deref() {
        cmd.args(["--profile", profile]);
    }

    cmd.args([selected.kind.cargo_flag(), &selected.target_name]);
    configure_strict_runtime_env(&mut cmd, strict_runtime);
    configure_dev_state_env(&mut cmd, watch, args.dev_state_reset);

    if !watch {
        if !args.passthrough.is_empty() {
            cmd.arg("--").args(args.passthrough.iter());
        }

        if supervise {
            run_with_restart_supervisor(
                cmd,
                RestartSupervisorOptions {
                    target_label,
                    max_restarts: 5,
                    crash_window: Duration::from_secs(60),
                    crash_threshold: Duration::from_secs(10),
                },
            )
        } else {
            let status = cmd.status().map_err(|err| err.to_string())?;
            if !status.success() {
                return Err(format!("cargo exited with status: {status}"));
            }
            Ok(())
        }
    } else {
        let build_env = capture_command_env(&cmd);
        dev_native_watch_build_and_run(
            &selected,
            args.profile.as_deref(),
            cmd,
            build_env,
            args.passthrough,
            WorkspaceWatchOptions {
                poll_interval: watch_poll_ms,
                supervise,
                probe_dir: args.watch_probe_dir,
                probe_timeout: Duration::from_millis(args.watch_probe_timeout_ms),
            },
            RestartSupervisorOptions {
                target_label,
                max_restarts: 20,
                crash_window: Duration::from_secs(60),
                crash_threshold: Duration::from_secs(10),
            },
        )
    }
}

fn configure_dev_state_env(cmd: &mut Command, watch: bool, dev_state_reset: bool) {
    if watch || dev_state_reset {
        cmd.env("FRET_DEV_STATE", "1");
        cmd.env("FRET_DEV_STATE_DEBOUNCE_MS", "0");
    }
    if dev_state_reset {
        cmd.env("FRET_DEV_STATE_RESET", "1");
    }
}

fn configure_strict_runtime_env(cmd: &mut Command, strict_runtime: bool) {
    cmd.env(
        "FRET_STRICT_RUNTIME",
        if strict_runtime { "1" } else { "0" },
    );
}

#[derive(Debug, Clone)]
struct WorkspaceWatchOptions {
    poll_interval: Duration,
    supervise: bool,
    probe_dir: Option<std::path::PathBuf>,
    probe_timeout: Duration,
}

#[derive(Debug, Clone)]
struct CapturedEnv(Vec<(std::ffi::OsString, std::ffi::OsString)>);

fn capture_command_env(cmd: &Command) -> CapturedEnv {
    let pairs = cmd
        .get_envs()
        .filter_map(|(key, value)| Some((key.to_os_string(), value?.to_os_string())));
    CapturedEnv(pairs.collect())
}

fn apply_captured_env(cmd: &mut Command, env: &CapturedEnv) {
    for (key, value) in env.0.iter() {
        cmd.env(key, value);
    }
}

fn dev_native_watch_build_and_run(
    selected: &SelectedNativeTarget,
    profile: Option<&str>,
    mut build_cmd: Command,
    build_env: CapturedEnv,
    passthrough: Vec<String>,
    watch: WorkspaceWatchOptions,
    supervisor_opts: RestartSupervisorOptions,
) -> Result<(), String> {
    eprintln!(
        "Watch: enabled (poll_ms={}, supervise={})",
        watch.poll_interval.as_millis(),
        watch.supervise
    );

    let mut probe_coordinator = watch
        .probe_dir
        .as_deref()
        .map(|dir| WatchProbeCoordinator::new(&selected.workspace_root, dir, watch.probe_timeout))
        .transpose()?;
    let restart_budget = NativeRestartBudget::new(
        Duration::from_millis(1_500),
        watch.probe_timeout,
        Duration::from_millis(10),
        supervisor_opts.crash_window,
        supervisor_opts.crash_threshold,
        supervisor_opts.max_restarts,
    )?;
    let mut restart_supervisor = NativeRestartSupervisor::new(
        &selected.workspace_root,
        supervisor_opts.target_label.clone(),
        restart_budget,
    )?;
    let mut watcher = WorkspaceWatch::new(&selected.workspace_root, watch.poll_interval)?;
    if let Some(coordinator) = probe_coordinator.as_ref() {
        watcher.exclude_subtree(coordinator.artifact_dir());
    }
    watcher.exclude_subtree(restart_supervisor.artifact_dir());
    watcher.baseline()?;
    let mut pending_probe: Option<PendingWatchProbe> = None;

    let exe = dev_native_exe_path(
        &selected.target_directory,
        selected.kind,
        &selected.target_name,
        profile,
    );

    'build_and_launch: loop {
        verify_pending_watch_probe_source(
            &probe_coordinator,
            &mut pending_probe,
            "source_changed_before_build",
        )?;
        let artifact = match restart_supervisor.build_candidate(&mut build_cmd, &exe, None) {
            NativeBuildOutcome::Ready(ready) => ready.into_artifact(),
            NativeBuildOutcome::Failed(failure) => {
                report_build_failure(&probe_coordinator, &mut pending_probe, &failure)?;
                eprintln!("error: {}", failure.message());
                eprintln!("  waiting for changes...");
                watcher.wait_for_change()?;
                pending_probe = accept_watch_probe_after_change(&mut probe_coordinator)?;
                build_cmd =
                    recreate_build_command(&build_cmd, &selected.invocation_root, &build_env);
                continue;
            }
        };
        verify_pending_watch_probe_source(
            &probe_coordinator,
            &mut pending_probe,
            "source_changed_before_spawn",
        )?;

        let mut crash_times: VecDeque<Instant> = VecDeque::new();
        let mut restarts = 0usize;
        let launch = native_launch_command(
            &artifact,
            &selected.invocation_root,
            &build_env,
            &passthrough,
        );
        let first_frame = pending_probe
            .as_ref()
            .map(PendingWatchProbe::first_frame_expectation);
        let mut child = match restart_supervisor.launch_initial_with_expectation(
            &artifact,
            &launch,
            first_frame.as_ref(),
        ) {
            Ok(child) => child,
            Err(error) => {
                if let (Some(coordinator), Some(probe)) =
                    (probe_coordinator.as_ref(), pending_probe.take())
                {
                    coordinator.censor(&probe, "child_spawn_failed")?;
                }
                return Err(error);
            }
        };
        let mut current_artifact = artifact;
        let mut active_probe = pending_probe.take();
        eprintln!("Watch: child started (pid={})", child.id());
        let mut start = Instant::now();
        let mut watch_schedule = WatchPollSchedule::new(start, watch.poll_interval);

        loop {
            poll_active_watch_probe(&probe_coordinator, &mut active_probe)?;

            if watch_schedule.scan_is_due(Instant::now()) && watcher.poll_changed()? {
                let mut next_probe = match accept_watch_probe_after_change(&mut probe_coordinator) {
                    Ok(probe) => probe,
                    Err(error) => {
                        eprintln!(
                            "warning: watch probe rejected while the current child remains active: {error}"
                        );
                        continue;
                    }
                };
                finalize_probe_before_restart(&probe_coordinator, &mut active_probe)?;
                verify_pending_watch_probe_source(
                    &probe_coordinator,
                    &mut next_probe,
                    "source_changed_before_build",
                )?;
                let mut candidate_build =
                    recreate_build_command(&build_cmd, &selected.invocation_root, &build_env);
                eprintln!(
                    "Watch: change detected, building replacement while pid={} remains active...",
                    child.id()
                );
                let next_artifact = match restart_supervisor.build_candidate(
                    &mut candidate_build,
                    &exe,
                    Some(&mut child),
                ) {
                    NativeBuildOutcome::Ready(ready) => ready.into_artifact(),
                    NativeBuildOutcome::Failed(failure) => {
                        report_build_failure(&probe_coordinator, &mut next_probe, &failure)?;
                        if failure.current_child_alive() == Some(true) {
                            eprintln!(
                                "error: replacement build failed; pid={} remains active ({})",
                                child.id(),
                                failure.message()
                            );
                        } else {
                            eprintln!("error: replacement build failed ({})", failure.message());
                        }
                        build_cmd = recreate_build_command(
                            &candidate_build,
                            &selected.invocation_root,
                            &build_env,
                        );
                        continue;
                    }
                };
                verify_pending_watch_probe_source(
                    &probe_coordinator,
                    &mut next_probe,
                    "source_changed_before_spawn",
                )?;
                let launch = native_launch_command(
                    &next_artifact,
                    &selected.invocation_root,
                    &build_env,
                    &passthrough,
                );
                let first_frame = next_probe
                    .as_ref()
                    .map(PendingWatchProbe::first_frame_expectation);
                eprintln!("Watch: replacement built, requesting bounded restart handoff...");
                let success = match restart_supervisor.restart_with_expectation(
                    &mut child,
                    &next_artifact,
                    &launch,
                    NativeRestartReason::SourceChanged,
                    first_frame,
                ) {
                    Ok(success) => success,
                    Err(failure) => {
                        censor_restart_failure(
                            &probe_coordinator,
                            &mut next_probe,
                            failure.kind(),
                        )?;
                        return Err(format!(
                            "native restart failed: {} (evidence: {})",
                            failure.message(),
                            failure.evidence_path().display()
                        ));
                    }
                };
                child = success.into_child();
                current_artifact = next_artifact;
                active_probe = next_probe;
                poll_active_watch_probe(&probe_coordinator, &mut active_probe)?;
                eprintln!(
                    "Watch: replacement committed its first frame (pid={})",
                    child.id()
                );
                crash_times.clear();
                restarts = 0;
                start = Instant::now();
                watch_schedule = WatchPollSchedule::new(start, watch.poll_interval);
                build_cmd =
                    recreate_build_command(&candidate_build, &selected.invocation_root, &build_env);
                continue;
            }

            if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
                finalize_probe_after_child_exit(&probe_coordinator, &mut active_probe)?;
                if status.success() || status.code() == Some(130) {
                    return Ok(());
                }

                let elapsed = Instant::now().duration_since(start);
                if !watch.supervise {
                    if elapsed <= supervisor_opts.crash_threshold {
                        print_repeated_crash_guidance(&supervisor_opts, "fast exit detected");
                    } else {
                        eprintln!("warning: process exited with status: {status}");
                    }
                    eprintln!("  waiting for changes (or press Ctrl+C to stop)...");
                    watcher.wait_for_change()?;
                    pending_probe = accept_watch_probe_after_change(&mut probe_coordinator)?;
                    build_cmd =
                        recreate_build_command(&build_cmd, &selected.invocation_root, &build_env);
                    continue 'build_and_launch;
                }

                record_crash(
                    &mut crash_times,
                    &mut restarts,
                    elapsed,
                    &supervisor_opts,
                    status.to_string(),
                )?;
                std::thread::sleep(Duration::from_millis(200));
                let launch = native_launch_command(
                    &current_artifact,
                    &selected.invocation_root,
                    &build_env,
                    &passthrough,
                );
                let success = restart_supervisor
                    .restart(
                        &mut child,
                        &current_artifact,
                        &launch,
                        NativeRestartReason::ChildCrash,
                    )
                    .map_err(|failure| {
                        format!(
                            "native crash restart failed: {} (evidence: {})",
                            failure.message(),
                            failure.evidence_path().display()
                        )
                    })?;
                child = success.into_child();
                eprintln!(
                    "Watch: child restarted after a committed frame (pid={})",
                    child.id()
                );
                start = Instant::now();
                watch_schedule = WatchPollSchedule::new(start, watch.poll_interval);
            }

            std::thread::sleep(
                watch_schedule.sleep_interval(Instant::now(), active_probe.is_some()),
            );
        }
    }
}

fn native_launch_command(
    artifact: &NativeExecutableArtifact,
    invocation_root: &Path,
    build_env: &CapturedEnv,
    passthrough: &[String],
) -> NativeLaunchCommand {
    let mut launch = NativeLaunchCommand::new(artifact, invocation_root);
    launch.envs(build_env.0.iter().map(|(key, value)| (key, value)));
    launch.args(passthrough);
    launch
}

fn report_build_failure(
    coordinator: &Option<WatchProbeCoordinator>,
    probe: &mut Option<PendingWatchProbe>,
    failure: &NativeBuildFailure,
) -> Result<(), String> {
    let (Some(coordinator), Some(probe)) = (coordinator.as_ref(), probe.take()) else {
        return Ok(());
    };
    match failure.kind() {
        NativeBuildFailureKind::BuildFailed => {
            coordinator.censor_with_build_exit_code(&probe, "build_failed", failure.exit_code())
        }
        NativeBuildFailureKind::BuiltExecutableUnavailable => {
            coordinator.censor(&probe, "built_executable_missing")
        }
        NativeBuildFailureKind::BuildProcessFailed
        | NativeBuildFailureKind::CurrentChildStatusUnavailable => {
            coordinator.censor(&probe, "build_process_failed")
        }
    }
}

fn censor_restart_failure(
    coordinator: &Option<WatchProbeCoordinator>,
    probe: &mut Option<PendingWatchProbe>,
    kind: NativeRestartFailureKind,
) -> Result<(), String> {
    let (Some(coordinator), Some(probe)) = (coordinator.as_ref(), probe.take()) else {
        return Ok(());
    };
    let reason = match kind {
        NativeRestartFailureKind::ArtifactChanged => "source_changed_before_spawn",
        NativeRestartFailureKind::ChildSpawnFailed => "child_spawn_failed",
        NativeRestartFailureKind::InvalidFirstFrameAcknowledgement => "invalid_committed_frame_ack",
        NativeRestartFailureKind::FirstFrameTimedOut => "present_timeout",
        NativeRestartFailureKind::HandoffRequestFailed
        | NativeRestartFailureKind::EarlyChildExit
        | NativeRestartFailureKind::CrashLoopExhausted => "child_exit_before_commit",
    };
    coordinator.censor(&probe, reason)
}

fn probe_sleep_interval(probe_active: bool, watch_poll_interval: Duration) -> Duration {
    if !probe_active {
        return watch_poll_interval;
    }

    watch_poll_interval.min(Duration::from_millis(10))
}

#[derive(Debug, Clone, Copy)]
struct WatchPollSchedule {
    interval: Duration,
    next_scan_at: Instant,
}

impl WatchPollSchedule {
    fn new(now: Instant, interval: Duration) -> Self {
        Self {
            interval,
            next_scan_at: now,
        }
    }

    fn scan_is_due(&mut self, now: Instant) -> bool {
        if now < self.next_scan_at {
            return false;
        }
        self.next_scan_at = now + self.interval;
        true
    }

    fn sleep_interval(&self, now: Instant, probe_active: bool) -> Duration {
        probe_sleep_interval(probe_active, self.interval)
            .min(self.next_scan_at.saturating_duration_since(now))
    }
}

fn recreate_build_command(
    previous: &Command,
    invocation_root: &Path,
    build_env: &CapturedEnv,
) -> Command {
    let mut next = Command::new("cargo");
    next.current_dir(invocation_root);
    next.args(previous.get_args());
    apply_captured_env(&mut next, build_env);
    next
}

fn accept_watch_probe_after_change(
    coordinator: &mut Option<WatchProbeCoordinator>,
) -> Result<Option<PendingWatchProbe>, String> {
    coordinator
        .as_mut()
        .map(WatchProbeCoordinator::accept_next_save)
        .transpose()
}

fn poll_active_watch_probe(
    coordinator: &Option<WatchProbeCoordinator>,
    active: &mut Option<PendingWatchProbe>,
) -> Result<(), String> {
    let (Some(coordinator), Some(probe)) = (coordinator.as_ref(), active.as_ref()) else {
        return Ok(());
    };
    let poll = match coordinator.poll_completed(probe) {
        Ok(poll) => poll,
        Err(error) => {
            let probe = active.take().expect("active watch probe checked above");
            coordinator.censor(&probe, "invalid_committed_frame_ack")?;
            eprintln!("warning: {error}");
            return Ok(());
        }
    };
    match poll {
        ProbePoll::Pending => Ok(()),
        ProbePoll::Committed => {
            active.take();
            Ok(())
        }
        ProbePoll::RightCensored => {
            active.take();
            Ok(())
        }
        ProbePoll::TimedOut => {
            let probe = active.take().expect("active watch probe checked above");
            coordinator.censor(&probe, "present_timeout")
        }
    }
}

fn verify_pending_watch_probe_source(
    coordinator: &Option<WatchProbeCoordinator>,
    pending: &mut Option<PendingWatchProbe>,
    reason: &str,
) -> Result<(), String> {
    let Some(probe) = pending.as_ref() else {
        return Ok(());
    };
    if let Err(error) = probe.verify_source_digest() {
        eprintln!("warning: {error}");
        let probe = pending.take().expect("pending watch probe checked above");
        if let Some(coordinator) = coordinator.as_ref() {
            coordinator.censor(&probe, reason)?;
        }
    }
    Ok(())
}

fn finalize_probe_before_restart(
    coordinator: &Option<WatchProbeCoordinator>,
    active: &mut Option<PendingWatchProbe>,
) -> Result<(), String> {
    poll_active_watch_probe(coordinator, active)?;
    if let (Some(coordinator), Some(probe)) = (coordinator.as_ref(), active.take()) {
        coordinator.censor(&probe, "superseded_by_new_save")?;
    }
    Ok(())
}

fn finalize_probe_after_child_exit(
    coordinator: &Option<WatchProbeCoordinator>,
    active: &mut Option<PendingWatchProbe>,
) -> Result<(), String> {
    poll_active_watch_probe(coordinator, active)?;
    if let (Some(coordinator), Some(probe)) = (coordinator.as_ref(), active.take()) {
        coordinator.censor(&probe, "child_exit_before_commit")?;
    }
    Ok(())
}

fn dev_native_exe_path(
    target_directory: &Path,
    kind: NativeTargetKind,
    target_name: &str,
    profile: Option<&str>,
) -> std::path::PathBuf {
    let mut path = target_directory.join(profile_output_dir(profile));
    if matches!(kind, NativeTargetKind::Example) {
        path = path.join("examples");
    }
    path = path.join(target_name);
    if cfg!(windows) {
        path.set_extension("exe");
    }
    path
}

fn profile_output_dir(profile: Option<&str>) -> String {
    match profile.unwrap_or("dev") {
        "dev" => "debug".to_string(),
        "release" => "release".to_string(),
        other => other.to_string(),
    }
}

struct WorkspaceWatch {
    root: std::path::PathBuf,
    poll_interval: Duration,
    excluded_roots: Vec<std::path::PathBuf>,
    last_sig: Option<u64>,
}

impl WorkspaceWatch {
    fn new(root: &Path, poll_interval: Duration) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|error| {
            format!("failed to resolve watch root `{}`: {error}", root.display())
        })?;
        Ok(Self {
            root,
            poll_interval,
            excluded_roots: Vec::new(),
            last_sig: None,
        })
    }

    fn exclude_subtree(&mut self, path: &Path) {
        if path.starts_with(&self.root) && !self.excluded_roots.iter().any(|root| root == path) {
            self.excluded_roots.push(path.to_path_buf());
        }
    }

    fn baseline(&mut self) -> Result<(), String> {
        self.last_sig = Some(self.scan_signature()?);
        Ok(())
    }

    fn poll_changed(&mut self) -> Result<bool, String> {
        let sig = self.scan_signature()?;
        let changed = self.last_sig.is_some_and(|previous| previous != sig);
        self.last_sig = Some(sig);
        Ok(changed)
    }

    fn wait_for_change(&mut self) -> Result<(), String> {
        loop {
            if self.poll_changed()? {
                return Ok(());
            }
            std::thread::sleep(self.poll_interval);
        }
    }

    fn scan_signature(&self) -> Result<u64, String> {
        use std::hash::Hasher as _;

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.walk_and_hash(&self.root, &mut hasher)?;
        Ok(hasher.finish())
    }

    fn walk_and_hash(
        &self,
        root: &Path,
        hasher: &mut std::collections::hash_map::DefaultHasher,
    ) -> Result<(), String> {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let read_dir = match std::fs::read_dir(&dir) {
                Ok(read_dir) => read_dir,
                Err(_) => continue,
            };

            for entry in read_dir.flatten() {
                let path = entry.path();
                if self
                    .excluded_roots
                    .iter()
                    .any(|excluded_root| path.starts_with(excluded_root))
                {
                    continue;
                }
                let file_name = entry.file_name();
                let file_name = file_name.to_string_lossy();

                if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    if should_skip_dir(&file_name) {
                        continue;
                    }
                    stack.push(path);
                    continue;
                }

                if !should_watch_file(&path) {
                    continue;
                }

                self.hash_file_stamp(&path, hasher)?;
            }
        }
        Ok(())
    }

    fn hash_file_stamp(
        &self,
        path: &Path,
        hasher: &mut std::collections::hash_map::DefaultHasher,
    ) -> Result<(), String> {
        use std::hash::Hash as _;

        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(_) => {
                path.to_string_lossy().hash(hasher);
                return Ok(());
            }
        };

        let modified = meta.modified().ok();
        let nanos = modified
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);

        path.to_string_lossy().hash(hasher);
        meta.len().hash(hasher);
        nanos.hash(hasher);
        Ok(())
    }
}

fn should_skip_dir(file_name: &str) -> bool {
    matches!(
        file_name,
        "target" | ".git" | ".fret" | "repo-ref" | "dist" | "node_modules"
    )
}

fn should_watch_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };

    matches!(
        ext,
        "rs" | "toml" | "lock" | "wgsl" | "ron" | "json" | "yaml" | "yml" | "html" | "css" | "svg"
    )
}

#[derive(Debug, Clone)]
struct RestartSupervisorOptions {
    target_label: String,
    max_restarts: usize,
    crash_window: Duration,
    crash_threshold: Duration,
}

fn run_with_restart_supervisor(
    mut cmd: Command,
    opts: RestartSupervisorOptions,
) -> Result<(), String> {
    let mut crash_times: VecDeque<Instant> = VecDeque::new();
    let mut restarts = 0usize;

    loop {
        let start = Instant::now();
        let status = cmd.status().map_err(|err| err.to_string())?;
        if status.success() || status.code() == Some(130) {
            return Ok(());
        }

        record_crash(
            &mut crash_times,
            &mut restarts,
            Instant::now().duration_since(start),
            &opts,
            status.to_string(),
        )?;

        std::thread::sleep(Duration::from_millis(200));
    }
}

fn record_crash(
    crash_times: &mut VecDeque<Instant>,
    restarts: &mut usize,
    elapsed: Duration,
    opts: &RestartSupervisorOptions,
    status: String,
) -> Result<(), String> {
    if elapsed <= opts.crash_threshold {
        crash_times.push_back(Instant::now());
    }
    while crash_times
        .front()
        .is_some_and(|time| Instant::now().duration_since(*time) > opts.crash_window)
    {
        crash_times.pop_front();
    }

    *restarts += 1;
    if *restarts > opts.max_restarts {
        eprintln!(
            "error: dev supervisor exceeded max restarts ({}) for `{}`.",
            opts.max_restarts, opts.target_label
        );
        print_repeated_crash_guidance(opts, "too many restarts");
        return Err(format!("process exited with status: {status}"));
    }

    if crash_times.len() >= 3 {
        print_repeated_crash_guidance(opts, "repeated fast exits detected");
    } else {
        eprintln!(
            "warning: process exited with status: {status} (restart {}/{})",
            restarts, opts.max_restarts
        );
    }

    Ok(())
}

fn print_repeated_crash_guidance(opts: &RestartSupervisorOptions, reason: &str) {
    eprintln!("warning: {reason} ({})", opts.target_label);
    eprintln!("  hint: rerun without --supervise if you want the first crash to stop immediately");
    eprintln!("  hint: rerun with --watch if you want rebuilds after source changes");
    eprintln!("  hint: inspect the app stderr/stdout around the first failing launch");
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    use fret_core::time::{Duration, Instant};

    use super::{
        NativeTargetKind, WatchPollSchedule, WorkspaceWatch, configure_strict_runtime_env,
        dev_native_exe_path, probe_sleep_interval, profile_output_dir,
    };

    fn temp_workspace(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after the epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fretboard-native-watch-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("create temporary workspace");
        root
    }

    #[test]
    fn probe_sleep_interval_is_short_only_while_probe_is_active() {
        assert_eq!(
            probe_sleep_interval(true, Duration::from_millis(800)),
            Duration::from_millis(10)
        );
        assert_eq!(
            probe_sleep_interval(true, Duration::from_millis(2)),
            Duration::from_millis(2)
        );
        assert_eq!(
            probe_sleep_interval(false, Duration::from_millis(800)),
            Duration::from_millis(800)
        );
    }

    #[test]
    fn active_probe_keeps_workspace_scans_on_the_watch_cadence() {
        let start = Instant::now();
        let watch_interval = Duration::from_millis(800);
        let mut schedule = WatchPollSchedule::new(start, watch_interval);

        assert!(schedule.scan_is_due(start));
        assert!(!schedule.scan_is_due(start + Duration::from_millis(10)));
        assert_eq!(
            schedule.sleep_interval(start + Duration::from_millis(10), true),
            Duration::from_millis(10)
        );
        assert_eq!(
            schedule.sleep_interval(start + Duration::from_millis(799), true),
            Duration::from_millis(1)
        );
        assert!(schedule.scan_is_due(start + watch_interval));
    }

    #[test]
    fn workspace_watch_ignores_a_probe_subtree_inside_the_workspace() {
        let root = temp_workspace("probe-exclusion");
        let source = root.join("src/main.rs");
        let probe_dir = root.join("artifacts/probe");
        std::fs::create_dir_all(source.parent().expect("source parent"))
            .expect("create source parent");
        std::fs::create_dir_all(&probe_dir).expect("create probe directory");
        std::fs::write(&source, "fn main() {}\n").expect("write source");

        let canonical_probe = probe_dir.canonicalize().expect("canonical probe directory");
        let mut watcher =
            WorkspaceWatch::new(&root, Duration::from_millis(1)).expect("create workspace watcher");
        watcher.exclude_subtree(&canonical_probe);
        watcher.baseline().expect("record watcher baseline");

        std::fs::write(probe_dir.join("outcome.json"), "probe-artifact")
            .expect("write probe artifact");
        assert!(
            !watcher.poll_changed().expect("scan ignored probe artifact"),
            "probe artifacts must not trigger a source restart"
        );

        std::fs::write(&source, "fn main() { println!(\"changed\"); }\n")
            .expect("write changed source");
        assert!(
            watcher.poll_changed().expect("scan source mutation"),
            "actual source changes must still trigger a restart"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn profile_output_dir_maps_dev_to_debug() {
        assert_eq!(profile_output_dir(None), "debug");
        assert_eq!(profile_output_dir(Some("dev")), "debug");
        assert_eq!(profile_output_dir(Some("release")), "release");
        assert_eq!(profile_output_dir(Some("bench-fast")), "bench-fast");
    }

    #[test]
    fn native_exe_path_places_examples_under_examples_dir() {
        let path = dev_native_exe_path(
            Path::new("/tmp/project/target"),
            NativeTargetKind::Example,
            "simple_todo",
            None,
        );
        assert!(path.ends_with("debug/examples/simple_todo"));
    }

    #[test]
    fn configure_strict_runtime_env_sets_explicit_value() {
        let mut cmd = Command::new("cargo");
        configure_strict_runtime_env(&mut cmd, true);
        let strict = cmd
            .get_envs()
            .find(|(key, _)| *key == OsStr::new("FRET_STRICT_RUNTIME"))
            .and_then(|(_, value)| value)
            .expect("strict runtime env should be set");
        assert_eq!(strict, "1");

        let mut cmd = Command::new("cargo");
        configure_strict_runtime_env(&mut cmd, false);
        let strict = cmd
            .get_envs()
            .find(|(key, _)| *key == OsStr::new("FRET_STRICT_RUNTIME"))
            .and_then(|(_, value)| value)
            .expect("strict runtime env should be set");
        assert_eq!(strict, "0");
    }
}
