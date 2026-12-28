//! `qcc-speech try`: a model on recordings from files, whole and as if spoken live.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use transcribe_cpp::CancelToken;

use crate::engine::{Engine, ModelFiles};
use crate::phrases::SAMPLE_RATE;

/// How much sound the app sends at a time.
const CHUNK: usize = SAMPLE_RATE / 10;

#[derive(clap::Args)]
pub struct Args {
    #[arg(long)]
    model: PathBuf,
    #[arg(long)]
    vad: PathBuf,
    #[arg(long)]
    pub threads: Option<usize>,
    /// Feed the sound as fast as it is spoken and print the text as it appears.
    #[arg(long)]
    live: bool,
    files: Vec<PathBuf>,
}

fn read(path: &Path) -> Result<Vec<f32>> {
    let mut wav = hound::WavReader::open(path).with_context(|| path.display().to_string())?;
    let spec = wav.spec();
    ensure!(spec.sample_rate as usize == SAMPLE_RATE && spec.channels == 1, "not 16 kHz mono");
    Ok(match spec.sample_format {
        hound::SampleFormat::Float => wav.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let full = f32::from(2u8).powi(i32::from(spec.bits_per_sample) - 1);
            wav.samples::<i32>().map(|s| s.map(|s| s as f32 / full)).collect::<Result<_, _>>()?
        }
    })
}

pub fn run(args: &Args, threads: usize) -> Result<()> {
    let files = ModelFiles { speech: args.model.clone(), vad: args.vad.clone() };
    let started = Instant::now();
    let mut engine = Engine::load(&files, threads, &CancelToken::new())?;
    eprintln!("loaded in {} ms, {threads} threads", started.elapsed().as_millis());
    for path in &args.files {
        let sound = read(path)?;
        let mut recording = engine.recording()?;
        let started = Instant::now();
        let mut spent = Duration::ZERO;
        for (index, chunk) in sound.chunks(CHUNK).enumerate() {
            if args.live {
                let spoken = Duration::from_secs_f64(
                    (index * CHUNK + chunk.len()) as f64 / SAMPLE_RATE as f64,
                );
                std::thread::sleep(spoken.saturating_sub(started.elapsed()));
            }
            recording.hear(chunk)?;
            while args.live && recording.next_job().is_some() {
                let working = Instant::now();
                let changed = recording.advance(&mut engine)?;
                spent += working.elapsed();
                if changed == Some(true) {
                    println!(
                        "{:6.2}s (+{:3} ms) {} | {}",
                        started.elapsed().as_secs_f64(),
                        working.elapsed().as_millis(),
                        recording.committed(),
                        recording.draft()
                    );
                }
            }
        }
        let finishing = Instant::now();
        let text = recording.finish(&mut engine)?.unwrap_or_default();
        println!("{}\t{text}", path.file_name().unwrap_or_default().to_string_lossy());
        eprintln!(
            "  {:.1} s of sound, {} ms for the whole, {} ms for the drafts",
            sound.len() as f64 / SAMPLE_RATE as f64,
            finishing.elapsed().as_millis(),
            spent.as_millis()
        );
    }
    Ok(())
}
