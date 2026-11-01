#[cfg(not(target_arch = "wasm32"))]
mod backend;
#[cfg(not(target_arch = "wasm32"))]
mod exact_mounted;
#[cfg(not(target_arch = "wasm32"))]
mod font_environment;
#[cfg(not(target_arch = "wasm32"))]
mod global_change;
#[cfg(not(target_arch = "wasm32"))]
mod lifecycle_backend;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod lifecycle_core_tests;
#[cfg(not(target_arch = "wasm32"))]
mod lifecycle_native;
#[cfg(not(target_arch = "wasm32"))]
mod lifecycle_script;
#[cfg(all(
    any(test, feature = "managed-validation-native"),
    not(target_arch = "wasm32")
))]
mod managed_validation_execution;
#[cfg(all(feature = "managed-validation-native", not(target_arch = "wasm32")))]
mod managed_validation_native;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_manifest_gpu_tests;
#[cfg(not(target_arch = "wasm32"))]
mod overlay;
#[cfg(all(
    test,
    feature = "scene-storage-diagnostics",
    not(target_arch = "wasm32")
))]
mod recorded_storage_tests;
#[cfg(not(target_arch = "wasm32"))]
mod report;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod resource_retirement_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod scene_buffer_tests;
#[cfg(not(target_arch = "wasm32"))]
mod typing;
#[cfg(not(target_arch = "wasm32"))]
mod unrelated_image;
#[cfg(not(target_arch = "wasm32"))]
mod virtual_results;
#[cfg(not(target_arch = "wasm32"))]
mod workload;

#[cfg(all(feature = "heap-profile", not(target_arch = "wasm32")))]
#[global_allocator]
static GLOBAL_ALLOCATOR: dhat::Alloc = dhat::Alloc;

use std::path::PathBuf;

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    #[default]
    LocalEdit,
    UnchangedPresent,
    PointerOnly,
    AllDirty,
    ScrollResults,
    TypingIme,
    NestedOverlay,
    GlobalChange,
    UnrelatedImage,
    VirtualResults,
    Lifecycle,
}

/// Internal vNext host/GPU evidence; not a public application starter.
#[derive(Debug, Parser)]
struct Args {
    /// Number of physically mounted static rows (not a virtualized logical row count).
    #[arg(long, default_value_t = 100, conflicts_with = "mounted_elements")]
    rows: usize,
    /// Exact unchanged committed records beside the two-record local panel (includes scaffold).
    #[arg(long)]
    mounted_elements: Option<usize>,
    /// Number of measured requests after warmup, each awaited through GPU completion.
    #[arg(long, default_value_t = 8)]
    frames: u32,
    #[arg(long, default_value_t = 2)]
    warmup: u32,
    /// Workload; lifecycle runs a separate destructive two-Window script.
    #[arg(long, value_enum, default_value_t = Scenario::LocalEdit)]
    scenario: Scenario,
    /// Run the fixed ten-checkpoint native Task script; requires managed-validation-native.
    #[arg(
        long,
        requires = "bundled_fonts",
        conflicts_with_all = [
            "scenario",
            "rows",
            "mounted_elements",
            "frames",
            "warmup",
            "direct_compact_reference",
            "heap_profile"
        ]
    )]
    managed_validation: bool,
    /// Use the opt-in direct compact reference for an exact-mounted static workload.
    #[arg(long)]
    direct_compact_reference: bool,
    /// Collect native phase and renderer counters; leave off for timing-only comparisons.
    #[arg(long)]
    diagnostics: bool,
    /// Inject the fixed bundled font profile; requires FRET_TEXT_SYSTEM_FONTS=0 at process start.
    #[arg(long)]
    bundled_fonts: bool,
    /// Hide the window; drawable acquisition depends on the native compositor.
    #[arg(long)]
    hidden: bool,
    /// Create a new JSON evidence file. Existing files are never overwritten.
    #[arg(long)]
    output: Option<PathBuf>,
    /// Write the standard DHAT heap profile to a new file.
    #[arg(long)]
    heap_profile: Option<PathBuf>,
    #[arg(long, default_value_t = 60)]
    timeout_secs: u64,
}

fn validate_heap_profile_request(heap_profile: Option<&std::path::Path>) -> anyhow::Result<()> {
    if heap_profile.is_some() {
        #[cfg(not(all(feature = "heap-profile", not(target_arch = "wasm32"))))]
        anyhow::bail!(
            "--heap-profile requires the native `heap-profile` feature; rebuild with `--features heap-profile`"
        );
    }
    Ok(())
}

fn validate_managed_validation_request(requested: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        !requested
            || cfg!(all(
                feature = "managed-validation-native",
                not(target_arch = "wasm32")
            )),
        "--managed-validation requires the native managed-validation-native feature"
    );
    Ok(())
}

fn validate_direct_compact_reference_request(args: &Args) -> anyhow::Result<()> {
    if !args.direct_compact_reference {
        return Ok(());
    }
    anyhow::ensure!(
        cfg!(feature = "scene-encoding-reference"),
        "--direct-compact-reference requires the `scene-encoding-reference` feature"
    );
    anyhow::ensure!(
        matches!(
            args.scenario,
            Scenario::LocalEdit
                | Scenario::UnchangedPresent
                | Scenario::PointerOnly
                | Scenario::AllDirty
        ),
        "--direct-compact-reference supports only local-edit, unchanged-present, pointer-only or all-dirty"
    );
    anyhow::ensure!(
        matches!(args.mounted_elements, Some(100 | 1000 | 10000)),
        "--direct-compact-reference requires --mounted-elements 100, 1000 or 10000"
    );
    anyhow::ensure!(
        args.bundled_fonts,
        "--direct-compact-reference requires --bundled-fonts"
    );
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    validate_managed_validation_request(args.managed_validation)?;
    #[cfg(all(feature = "managed-validation-native", not(target_arch = "wasm32")))]
    if args.managed_validation {
        return managed_validation_native::run(args);
    }
    validate_direct_compact_reference_request(&args)?;
    validate_heap_profile_request(args.heap_profile.as_deref())?;
    #[cfg(not(target_arch = "wasm32"))]
    font_environment::validate_request(args.bundled_fonts, args.diagnostics)?;
    if let Some(scale) = args.mounted_elements {
        anyhow::ensure!(
            matches!(scale, 100 | 1000 | 10000),
            "--mounted-elements must be 100, 1000 or 10000"
        );
        anyhow::ensure!(
            matches!(
                args.scenario,
                Scenario::LocalEdit
                    | Scenario::UnchangedPresent
                    | Scenario::PointerOnly
                    | Scenario::AllDirty
            ),
            "--mounted-elements requires local-edit, unchanged-present, pointer-only or all-dirty"
        );
        anyhow::ensure!(
            args.bundled_fonts,
            "--mounted-elements requires --bundled-fonts"
        );
    }
    if args.scenario == Scenario::Lifecycle {
        anyhow::ensure!(
            args.warmup == 0 && args.frames == 16,
            "lifecycle is one destructive script: requires --warmup 0 --frames 16"
        );
        anyhow::ensure!(args.bundled_fonts, "lifecycle requires --bundled-fonts");
        anyhow::ensure!(
            args.heap_profile.is_none(),
            "lifecycle has no admitted heap-profile boundary; use an unprofiled diagnostic run"
        );
        anyhow::ensure!(
            (1..=300).contains(&args.timeout_secs),
            "timeout must be 1..=300 seconds"
        );
        #[cfg(not(target_arch = "wasm32"))]
        return lifecycle_native::run(args);
    }
    anyhow::ensure!((1..=10_000).contains(&args.rows), "rows must be 1..=10000");
    anyhow::ensure!(
        args.scenario != Scenario::VirtualResults || matches!(args.rows, 100 | 1000 | 10000),
        "virtual-results rows must be the logical scale 100, 1000 or 10000"
    );
    anyhow::ensure!(
        args.scenario != Scenario::ScrollResults || args.rows >= 32,
        "scroll-results requires at least 32 physically mounted rows"
    );
    anyhow::ensure!(
        (1..=10_000).contains(&args.frames),
        "frames must be 1..=10000"
    );
    anyhow::ensure!(args.warmup <= 10_000, "warmup must be <=10000");
    anyhow::ensure!(
        args.scenario != Scenario::TypingIme
            || (args.frames.is_multiple_of(8) && args.warmup.is_multiple_of(8)),
        "typing-ime requires frames and warmup to be multiples of eight"
    );
    anyhow::ensure!(
        args.scenario != Scenario::NestedOverlay
            || (args.frames.is_multiple_of(16) && args.warmup.is_multiple_of(16)),
        "nested-overlay requires frames and warmup to be multiples of sixteen"
    );
    anyhow::ensure!(
        args.scenario != Scenario::GlobalChange
            || (args.frames.is_multiple_of(4) && args.warmup.is_multiple_of(4)),
        "global-change requires frames and warmup to be multiples of four"
    );
    anyhow::ensure!(
        args.scenario != Scenario::UnrelatedImage
            || (args.frames.is_multiple_of(2) && args.warmup.is_multiple_of(2)),
        "unrelated-image requires frames and warmup to be multiples of two"
    );
    anyhow::ensure!(
        args.scenario != Scenario::VirtualResults
            || (args.frames.is_multiple_of(8) && args.warmup.is_multiple_of(8)),
        "virtual-results requires frames and warmup to be multiples of eight"
    );
    anyhow::ensure!(
        (1..=300).contains(&args.timeout_secs),
        "timeout must be 1..=300 seconds"
    );
    #[cfg(not(target_arch = "wasm32"))]
    return native::run(args);
    #[cfg(target_arch = "wasm32")]
    anyhow::bail!("this internal probe requires a native host and an actual GPU");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_validation_route_accepts_defaults_and_requires_fixed_fonts() {
        assert!(Args::try_parse_from(["probe", "--managed-validation"]).is_err());
        let args = Args::try_parse_from(["probe", "--managed-validation", "--bundled-fonts"])
            .expect("unprovided old defaults must not conflict with the fixed script");
        assert!(args.managed_validation);
        assert_eq!(
            validate_managed_validation_request(true).is_ok(),
            cfg!(all(
                feature = "managed-validation-native",
                not(target_arch = "wasm32")
            ))
        );
        assert!(validate_managed_validation_request(false).is_ok());
    }

    #[test]
    fn managed_validation_route_rejects_explicit_old_workload_and_cost_selectors() {
        for old in [
            &["--scenario", "local-edit"][..],
            &["--rows", "100"],
            &["--mounted-elements", "100"],
            &["--frames", "8"],
            &["--warmup", "2"],
            &["--direct-compact-reference"],
            &["--heap-profile", "unused-validation-profile.json"],
        ] {
            let mut argv = vec!["probe", "--managed-validation", "--bundled-fonts"];
            argv.extend_from_slice(old);
            assert!(Args::try_parse_from(argv).is_err(), "old selector: {old:?}");
        }
    }

    #[cfg(not(all(feature = "heap-profile", not(target_arch = "wasm32"))))]
    #[test]
    fn heap_profile_request_is_rejected_without_creating_the_requested_file() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fret-vnext-render-probe-heap-profile-rejected-{}-{suffix}",
            std::process::id(),
        ));
        assert!(!path.exists());
        let error = validate_heap_profile_request(Some(&path)).unwrap_err();
        assert!(error.to_string().contains("--heap-profile"));
        assert!(!path.exists());
    }

    #[test]
    fn direct_reference_flag_is_always_parsed_and_defaults_to_current() {
        let mut args = Args::try_parse_from(["probe"]).unwrap();
        assert!(!args.direct_compact_reference);
        args.scenario = Scenario::Lifecycle;
        assert!(validate_direct_compact_reference_request(&args).is_ok());

        let args = Args::try_parse_from(["probe", "--direct-compact-reference"]).unwrap();
        assert!(args.direct_compact_reference);
    }

    #[cfg(not(feature = "scene-encoding-reference"))]
    #[test]
    fn direct_reference_request_is_rejected_without_the_feature() {
        let args = Args::try_parse_from([
            "probe",
            "--direct-compact-reference",
            "--mounted-elements",
            "100",
            "--bundled-fonts",
        ])
        .unwrap();
        let error = validate_direct_compact_reference_request(&args).unwrap_err();
        assert!(error.to_string().contains("scene-encoding-reference"));
    }

    #[cfg(feature = "scene-encoding-reference")]
    #[test]
    fn direct_reference_admission_requires_an_exact_static_bundled_workload() {
        let mut args = Args::try_parse_from([
            "probe",
            "--direct-compact-reference",
            "--mounted-elements",
            "100",
            "--bundled-fonts",
        ])
        .unwrap();
        for scenario in [
            Scenario::LocalEdit,
            Scenario::UnchangedPresent,
            Scenario::PointerOnly,
            Scenario::AllDirty,
        ] {
            args.scenario = scenario;
            for scale in [100, 1000, 10000] {
                args.mounted_elements = Some(scale);
                assert!(validate_direct_compact_reference_request(&args).is_ok());
            }
        }
        for scenario in [
            Scenario::ScrollResults,
            Scenario::TypingIme,
            Scenario::NestedOverlay,
            Scenario::GlobalChange,
            Scenario::UnrelatedImage,
            Scenario::VirtualResults,
            Scenario::Lifecycle,
        ] {
            args.scenario = scenario;
            let error = validate_direct_compact_reference_request(&args).unwrap_err();
            assert!(error.to_string().contains("supports only"));
        }
        args.scenario = Scenario::LocalEdit;
        for scale in [None, Some(101)] {
            args.mounted_elements = scale;
            let error = validate_direct_compact_reference_request(&args).unwrap_err();
            assert!(error.to_string().contains("--mounted-elements"));
        }
        args.mounted_elements = Some(100);
        args.bundled_fonts = false;
        let error = validate_direct_compact_reference_request(&args).unwrap_err();
        assert!(error.to_string().contains("--bundled-fonts"));
    }
}
