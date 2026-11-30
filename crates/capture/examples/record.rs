//! Records for a while and says how it went. Try it in the sandbox first:
//!
//!   scripts/hypr-sandbox.sh target/release/examples/record screen out.mp4 5 [sound] [pause]

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use screenforge_capture::record::{Plan, Recording};
use screenforge_capture::sound::Listener;
use screenforge_capture::wayland::Target;
use screenforge_hypr::{Hyprland, Rect};

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().collect();
    let hyprland = Hyprland::current().context("this is not Hyprland")?;
    let asked = arguments.get(1).map_or("screen", String::as_str);
    let has = |word: &str| arguments.iter().any(|argument| argument == word);
    let refresh = hyprland
        .monitors()?
        .iter()
        .find(|monitor| monitor.name == asked)
        .map_or(60.0, |monitor| monitor.refresh_rate);
    let (target, place) = if let Some(digits) = asked.strip_prefix("0x") {
        let window = hyprland.window(asked)?.context("no such window")?;
        let address = u64::from_str_radix(digits, 16)?;
        (Target::Window(address), window.area())
    } else {
        let monitors = hyprland.monitors()?;
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.name == asked)
            .unwrap_or(&monitors[0]);
        (Target::Screen(monitor.name.clone()), monitor.area())
    };
    let output = PathBuf::from(arguments.get(2).context("where to?")?);
    let seconds: f64 = arguments.get(3).map_or(Ok(5.0), |text| text.parse())?;
    let recording = Recording::start(
        Plan {
            target,
            place,
            part: has("part").then_some(Rect {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            }),
            fps: 60.0,
            refresh,
            output: output.clone(),
            microphone: if has("sound") {
                let found = screenforge_capture::sound::microphones()?;
                println!("microphones: {}", found.len());
                found
                    .first()
                    .map(|microphone| Listener::start(&microphone.id))
                    .transpose()?
                    .map(|ear| std::sync::Arc::new(std::sync::Mutex::new(ear)))
            } else {
                None
            },
            playing: has("sound"),
            camera: if has("camera") {
                let found = screenforge_capture::camera::cameras();
                let camera = screenforge_capture::camera::Camera::open(
                    &found.first().context("no camera")?.id,
                )?;
                Some((
                    std::sync::Arc::new(camera),
                    output.with_extension("camera.mp4"),
                ))
            } else {
                None
            },
        },
        Some(hyprland),
    )?;
    println!("{}", recording.describe());
    let wait = |seconds: f64| {
        let started = std::time::Instant::now();
        while started.elapsed().as_secs_f64() < seconds {
            std::thread::sleep(Duration::from_millis(20));
            if let Some(ended) = recording.ended() {
                println!("ended by itself: {ended:?}");
                break;
            }
        }
    };
    if has("pause") {
        wait(seconds / 2.0);
        recording.pause();
        wait(1.5);
        recording.resume();
        wait(seconds / 2.0);
    } else {
        wait(seconds);
    }
    let stopping = std::time::Instant::now();
    let finished = recording.stop()?;
    println!(
        "{:.3} s, {} pictures, {} late, {} events, sound {}, stopped in {:?}",
        finished.duration,
        finished.pictures,
        finished.late,
        finished.events.len(),
        finished.has_sound,
        stopping.elapsed()
    );
    if let Some(blind) = finished.blind {
        println!("blind: {blind}");
    }
    // How many of each kind, and nothing of what they were.
    let mut kinds = std::collections::BTreeMap::new();
    for event in &finished.events {
        *kinds.entry(event.kind).or_insert(0) += 1;
    }
    println!("{kinds:?} bounds {:?}", finished.bounds.map(|b| b.len()));
    Ok(())
}
