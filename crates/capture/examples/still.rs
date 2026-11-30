//! Takes a still of the first screen, or of a window. Try it in the sandbox first.

use anyhow::{Context, Result};
use screenforge_capture::still::Stills;
use screenforge_capture::wayland::{Session, Target};

fn main() -> Result<()> {
    let output = std::env::args().nth(1).context("where to?")?;
    let target = match std::env::args().nth(2) {
        Some(name) => match name.strip_prefix("0x") {
            Some(digits) => Target::Window(u64::from_str_radix(digits, 16)?),
            None => Target::Screen(name),
        },
        None => Target::Screen(
            Session::open()?
                .screens()
                .next()
                .context("no screen")?
                .to_owned(),
        ),
    };
    let mut stills = Stills::open()?;
    let started = std::time::Instant::now();
    let still = stills.take(&target)?;
    let took = started.elapsed();
    let started = std::time::Instant::now();
    std::fs::write(output, still.png()?)?;
    println!(
        "{}x{} in {took:?}, as PNG in {:?}",
        still.width,
        still.height,
        started.elapsed()
    );
    Ok(())
}
