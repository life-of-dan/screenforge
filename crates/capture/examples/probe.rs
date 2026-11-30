//! Takes pictures in the sandbox and says how it went.
//!
//!   scripts/hypr-sandbox.sh target/debug/examples/probe [window]

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use screenforge_capture::gpu::{Converter, Fit, Gpu, Source};
use screenforge_capture::wayland::{Outcome, Session, Target};

fn main() -> Result<()> {
    let gpu = Gpu::open()?;
    let mut session = Session::open()?;
    let screens: Vec<_> = session.screens().map(str::to_owned).collect();
    println!(
        "gpu {} shares {} screens {screens:?} windows {}",
        gpu.name,
        gpu.shares,
        session.captures_windows()
    );
    let target = match std::env::args().nth(1) {
        Some(address) => Target::Window(u64::from_str_radix(address.trim_start_matches("0x"), 16)?),
        None => Target::Screen(screens[0].clone()),
    };
    let buffer = session.buffer(&gpu, &target)?.context("nothing there")?;
    println!(
        "buffer {:?} {:?} shared {}",
        buffer.size(),
        buffer.format,
        buffer.is_shared()
    );
    let (w, h) = buffer.size();
    let size = (w & !1, h & !1);
    let converter = Converter::new(&gpu, size)?;
    let slot = converter.slot();
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    let mut took = Vec::new();
    let mut last = None;
    let mut unchanged = 0;
    let mut bytes = Vec::new();
    let mut seen = Vec::new();
    for index in 0..300 {
        let before = Instant::now();
        let outcome = session.take(
            &target,
            &buffer,
            index > 0,
            Duration::from_millis(500),
            &stop,
        )?;
        session.check()?;
        match outcome {
            Outcome::Taken { at, upside_down } => {
                if let Some(last) = last {
                    took.push((at - last) as f64 / 1e6);
                }
                last = Some(at);
                if let Ok(ms) = std::env::var("WAIT_MS") {
                    std::thread::sleep(Duration::from_millis(ms.parse()?));
                }
                buffer.upload(&gpu);
                let done = converter.convert(
                    &Source {
                        texture: &buffer.texture,
                        format: buffer.format,
                        upside_down,
                        fit: Fit::whole(buffer.size(), size),
                    },
                    &slot,
                );
                converter.wait(done)?;
                converter.read(&slot, &mut bytes)?;
                let middle = (size.1 / 2 * size.0 + size.0 / 2) as usize;
                seen.push(bytes[middle]);
            }
            Outcome::Unchanged => unchanged += 1,
            other => {
                println!("{index}: {other:?} after {:?}", before.elapsed());
                break;
            }
        }
    }
    took.sort_by(f64::total_cmp);
    let median = took.get(took.len() / 2).copied().unwrap_or(0.0);
    println!(
        "{} pictures, {unchanged} unchanged, in {:?}; median gap {median:.2} ms, worst {:.2} ms",
        seen.len(),
        started.elapsed(),
        took.last().copied().unwrap_or(0.0)
    );
    let mut steps = std::collections::BTreeMap::new();
    for pair in seen.windows(2) {
        *steps
            .entry(i32::from(pair[1]) - i32::from(pair[0]))
            .or_insert(0) += 1;
    }
    println!("steps {steps:?}");
    Ok(())
}
