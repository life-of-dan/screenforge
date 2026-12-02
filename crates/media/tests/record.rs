//! Recording with the FFmpeg that is installed, whose options change between versions. Skipped
//! where there is none.

use std::io::Write;

use screenforge_media::{Ffmpeg, RecordPlan, Samples};

const FPS: usize = 30;
const SIZE: (usize, usize) = (320, 180);

#[test]
fn pictures_and_sound_become_a_recording() {
    let Ok(ffmpeg) = Ffmpeg::find() else {
        assert!(std::env::var_os("SCREENFORGE_REQUIRE_GPU").is_none());
        eprintln!("SKIPPED: FFmpeg is not installed");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for sound in [None, Some((48_000, 2))] {
        let output = dir.path().join("recording.mp4");
        let mut recorder = ffmpeg
            .record(&RecordPlan {
                output: output.clone(),
                width: SIZE.0 as u32,
                height: SIZE.1 as u32,
                fps: FPS as f64,
                encoder: "libx264",
                sound: sound.map(|(rate, channels)| Samples { rate, channels }),
            })
            .unwrap();
        let mut pictures = recorder.pictures.take().unwrap();
        let samples = recorder.sound.take();
        let listener = std::thread::spawn(move || {
            if let Some(mut samples) = samples {
                let second = vec![0u8; 48_000 * 2 * size_of::<f32>()];
                samples.write_all(&second).unwrap();
            }
        });
        for shade in 0..FPS {
            let mut picture = vec![shade as u8 * 4 + 16; SIZE.0 * SIZE.1];
            picture.resize(SIZE.0 * SIZE.1 * 3 / 2, 128);
            pictures.write_all(&picture).unwrap();
        }
        drop(pictures);
        listener.join().unwrap();
        recorder.finish().unwrap();
        let probe = ffmpeg.probe(&output).unwrap();
        assert_eq!(probe.has_audio, sound.is_some());
        let seconds = probe.duration.unwrap();
        assert!((seconds - 1.0).abs() < 0.1, "it lasts {seconds}");
    }
}
