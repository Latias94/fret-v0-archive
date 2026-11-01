import datetime, json, os, pathlib, subprocess, sys
root = pathlib.Path(__file__).parent
env = dict(os.environ, CARGO_BUILD_JOBS="1", CARGO_INCREMENTAL="0", CARGO_TARGET_DIR="/Users/frankorz/codes/rust/fret/target")
expected_worktree = pathlib.Path("/Users/frankorz/codes/rust/fret/.worktrees/refactor/u15a-gallery-owner-imports").resolve()
for check in json.loads(pathlib.Path(sys.argv[1]).read_text()):
    assert pathlib.Path(check["cwd"]).resolve() == expected_worktree, "validation command must use the selected implementation worktree"
    check_env = dict(env, **check.get("env_overrides", {}))
    out = root / "validation" / check["label"]
    out.mkdir(parents=True, exist_ok=False)
    started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    (out / "command.json").write_text(json.dumps(dict(check, started_utc=started, env_overrides={k: check_env[k] for k in ["CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_TARGET_DIR", *check.get("env_overrides", {})]}), indent=2)+"\n")
    print(check["label"] + " START", flush=True)
    with (out / "stdout.log").open("wb") as stdout, (out / "stderr.log").open("wb") as stderr:
        result = subprocess.run(check["argv"], cwd=check["cwd"], env=check_env, stdout=stdout, stderr=stderr)
    (out / "result.json").write_text(json.dumps(dict(exit_code=result.returncode, started_utc=started, finished_utc=datetime.datetime.now(datetime.timezone.utc).isoformat()), indent=2)+"\n")
    print(check["label"] + " EXIT " + str(result.returncode), flush=True)
    if result.returncode:
        print((out / "stderr.log").read_text(errors="replace")[-12000:], flush=True)
