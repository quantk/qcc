//! `qcc-speech`: speech to text on this computer. A process of its own, so that a crash of the
//! engine, or its memory, never takes the daemon with it. The `local-voice` plugin starts it.

mod download;
mod engine;
mod phrases;
mod serve;
mod try_out;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "Turns speech into text on this computer")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Recognize recordings sent on stdin, answering on stdout.
    Serve {
        #[arg(long)]
        threads: Option<usize>,
        /// End after so many seconds without a recording, which frees the model's memory.
        #[arg(long, default_value_t = 300)]
        idle: u64,
    },
    /// Download a model's file, going on where an earlier try stopped.
    Download {
        #[arg(long)]
        url: String,
        #[arg(long)]
        sha256: String,
        #[arg(long)]
        size: u64,
        #[arg(long)]
        to: PathBuf,
    },
    /// Say how much of each file is there: its size, and that of its unfinished download.
    Files { files: Vec<PathBuf> },
    /// Delete files and their unfinished downloads.
    Remove { files: Vec<PathBuf> },
    /// Recognize 16 kHz mono WAV files and print the text: to try a model from a terminal.
    Try(try_out::Args),
}

/// Half of the processor, and no more than six threads: with more the text comes hardly sooner,
/// and there is less left for the agents at work.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |all| (all.get() / 2).clamp(1, 6))
}

fn size(path: &std::path::Path) -> Option<u64> {
    path.metadata().ok().map(|file| file.len())
}

/// How the plugin learns that no model can run here.
const PROCESSOR_TOO_OLD: u8 = 3;

/// The engine is built with these for x86-64 (`.cargo/config.toml`) and does not look whether
/// they are there: without them it would die of the first one it meets.
#[cfg(target_arch = "x86_64")]
fn processor_will_do() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("f16c")
        && std::arch::is_x86_feature_detected!("bmi2")
}

#[cfg(not(target_arch = "x86_64"))]
fn processor_will_do() -> bool {
    true
}

/// A core dump would leave what the user said on the disk, and the end of a crashed engine is
/// told only once the dump is written. On macOS programs leave none by default.
fn leave_no_core_dump() {
    #[cfg(target_os = "linux")]
    if let Err(error) =
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)
    {
        eprintln!("core dumps stay on: {error}");
    }
}

fn main() -> anyhow::Result<ExitCode> {
    let args = Args::parse();
    if !processor_will_do() {
        eprintln!("qcc-speech needs a processor with AVX2, FMA, F16C and BMI2");
        return Ok(ExitCode::from(PROCESSOR_TOO_OLD));
    }
    transcribe_cpp::disable_logging();
    match args.command {
        Command::Serve { threads: count, idle } => {
            leave_no_core_dump();
            serve::serve(count.unwrap_or_else(threads), Duration::from_secs(idle))?;
        }
        Command::Download { url, sha256, size, to } => {
            if !download::download(&download::Download { url, sha256, size, to }) {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Files { files } => {
            for file in files {
                let line = serde_json::json!({
                    "file": file, "size": size(&file), "partial": size(&download::partial(&file)),
                });
                println!("{line}");
            }
        }
        Command::Remove { files } => {
            for file in files.iter().flat_map(|file| [file.clone(), download::partial(file)]) {
                match std::fs::remove_file(&file) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        return Err(error.into());
                    }
                    _ => {}
                }
            }
        }
        Command::Try(args) => try_out::run(&args, args.threads.unwrap_or_else(threads))?,
    }
    Ok(ExitCode::SUCCESS)
}
