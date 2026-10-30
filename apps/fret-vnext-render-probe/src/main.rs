#[cfg(not(target_arch = "wasm32"))]
mod backend;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
mod report;
#[cfg(not(target_arch = "wasm32"))]
mod workload;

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
}

/// Internal vNext host/GPU evidence; not a public application starter.
#[derive(Debug, Parser)]
struct Args {
    /// Number of physically mounted static rows (not a virtualized logical row count).
    #[arg(long, default_value_t = 100)]
    rows: usize,
    /// Number of measured requests after warmup, each awaited through GPU completion.
    #[arg(long, default_value_t = 8)]
    frames: u32,
    #[arg(long, default_value_t = 2)]
    warmup: u32,
    /// Steady workload; startup, child creation, resize and close run in every scenario.
    #[arg(long, value_enum, default_value_t = Scenario::LocalEdit)]
    scenario: Scenario,
    /// Collect native phase and renderer counters; leave off for timing-only comparisons.
    #[arg(long)]
    diagnostics: bool,
    /// Hide the window; drawable acquisition depends on the native compositor.
    #[arg(long)]
    hidden: bool,
    /// Create a new JSON evidence file. Existing files are never overwritten.
    #[arg(long)]
    output: Option<PathBuf>,
    #[arg(long, default_value_t = 60)]
    timeout_secs: u64,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    anyhow::ensure!((1..=10_000).contains(&args.rows), "rows must be 1..=10000");
    anyhow::ensure!(
        (1..=10_000).contains(&args.frames),
        "frames must be 1..=10000"
    );
    anyhow::ensure!(args.warmup <= 10_000, "warmup must be <=10000");
    anyhow::ensure!(
        (1..=300).contains(&args.timeout_secs),
        "timeout must be 1..=300 seconds"
    );
    #[cfg(not(target_arch = "wasm32"))]
    return native::run(args);
    #[cfg(target_arch = "wasm32")]
    anyhow::bail!("this internal probe requires a native host and an actual GPU");
}
