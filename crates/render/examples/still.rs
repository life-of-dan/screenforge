//! Draws a moment of a project as a picture:
//!
//!   cargo run -p screenforge-render --example still project.json 2.5 out.png

use anyhow::{Context, Result};
use screenforge_render::export::{Resolution, still};

fn main() -> Result<()> {
    let mut words = std::env::args().skip(1);
    let mut next = || words.next().context("project, seconds and output, please");
    let project = serde_json::from_slice(&std::fs::read(next()?)?)?;
    let time = next()?.parse()?;
    let picture = still(&project, time, Resolution::P1080)?;
    std::fs::write(next()?, picture.png()?)?;
    println!("missing: {:?}", picture.missing);
    Ok(())
}
