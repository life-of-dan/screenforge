//! The sounds of clicks: a port of `src/lib/effects/cursor/audio.ts`.
//!
//! The mice are recordings. The others are made: a burst of filtered noise and a few tones that die
//! away.

use std::f64::consts::TAU;

const RATE: f64 = 48_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Mouse,
    Mouse2,
    Soft,
    Trackpad,
}

enum Layer {
    Noise {
        high_pass: f64,
        low_pass: f64,
        tau: f64,
        gain: f64,
    },
    Tone {
        from: f64,
        /// Where it sweeps to, and in how long.
        to: Option<(f64, f64)>,
        tau: f64,
        gain: f64,
        attack: f64,
    },
}

const fn tone(from: f64, tau: f64, gain: f64) -> Layer {
    Layer::Tone {
        from,
        to: None,
        tau,
        gain,
        attack: 0.0004,
    }
}

static SOFT: [Layer; 3] = [
    Layer::Noise {
        high_pass: 350.0,
        low_pass: 2600.0,
        tau: 0.0022,
        gain: 0.55,
    },
    tone(1450.0, 0.0045, 0.22),
    Layer::Tone {
        from: 230.0,
        to: Some((170.0, 0.03)),
        tau: 0.01,
        gain: 0.45,
        attack: 0.0004,
    },
];

static TRACKPAD: [Layer; 3] = [
    Layer::Tone {
        from: 270.0,
        to: Some((175.0, 0.02)),
        tau: 0.011,
        gain: 0.85,
        attack: 0.0008,
    },
    Layer::Noise {
        high_pass: 1600.0,
        low_pass: 7000.0,
        tau: 0.0013,
        gain: 0.32,
    },
    tone(2150.0, 0.0035, 0.14),
];

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!("../../../src/assets/sounds/clicks/", $name, ".wav")).as_slice()
    };
}

impl Sound {
    pub fn read(name: &str) -> Option<Self> {
        Some(match name {
            "mouse" => Self::Mouse,
            "mouse-2" => Self::Mouse2,
            "soft" => Self::Soft,
            "trackpad" => Self::Trackpad,
            _ => return None,
        })
    }

    /// Brings them all to the same loudness.
    fn level(self) -> f64 {
        match self {
            Self::Mouse => 0.596,
            Self::Mouse2 => 0.767,
            Self::Soft => 0.684,
            Self::Trackpad => 0.351,
        }
    }

    fn recording(self, release: bool) -> Option<&'static [u8]> {
        match (self, release) {
            (Self::Mouse, false) => Some(recording!("mouse-press")),
            (Self::Mouse, true) => Some(recording!("mouse-release")),
            (Self::Mouse2, false) => Some(recording!("mouse-2-press")),
            (Self::Mouse2, true) => Some(recording!("mouse-2-release")),
            _ => None,
        }
    }
}

/// A button going down, or up again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub release: bool,
    /// Which click, which varies how it sounds.
    pub index: usize,
}

/// The shortest press that is heard to end: a tap's end would blur into its beginning.
const SHORTEST: f64 = 0.04;

/// From when the button went down, and all its ups and downs.
pub fn hits(clicks: &[f64], presses: &[(f64, bool)]) -> Vec<Hit> {
    let mut releases: Vec<f64> = presses
        .iter()
        .filter(|(_, down)| !down)
        .map(|(t, _)| *t)
        .collect();
    releases.sort_by(f64::total_cmp);
    let mut next = 0;
    let mut out = Vec::new();
    for (index, click) in clicks.iter().enumerate() {
        out.push(Hit {
            t: *click,
            release: false,
            index,
        });
        while next < releases.len() && releases[next] <= *click {
            next += 1;
        }
        if let Some(t) = releases.get(next).copied() {
            if t - click >= SHORTEST {
                out.push(Hit {
                    t,
                    release: true,
                    index,
                });
            }
            next += 1;
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// The generator the editor uses, so that the same click sounds the same.
fn random(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// Pitch and loudness vary a little, so that many clicks do not sound like a machine.
fn variation(index: usize) -> (f64, f64) {
    let mut random = random((index as u32).wrapping_mul(7919).wrapping_add(17));
    let pitch = 1.0 + (random() - 0.5) * 0.06;
    (pitch, 10.0_f64.powf((random() - 0.5) * 3.0 / 20.0))
}

/// How loud a layer is, some time after its start.
fn decay(since: f64, attack: f64, tau: f64) -> f64 {
    if since < attack {
        since / attack
    } else {
        (-(since - attack) / tau).exp()
    }
}

/// A second order filter, as browsers have them.
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Filter {
    fn new(frequency: f64, is_high: bool) -> Self {
        let w = TAU * frequency / RATE;
        // Browsers take the Q of these in decibels.
        let alpha = w.sin() / (2.0 * 10.0_f64.powf(0.7 / 20.0));
        let c = w.cos();
        let side = if is_high { 1.0 + c } else { 1.0 - c };
        let middle = if is_high { -side } else { side };
        let a0 = 1.0 + alpha;
        Self {
            b: [side / 2.0 / a0, middle / a0, side / 2.0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }

    fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The samples of a 16-bit mono WAV file.
fn samples(wav: &[u8]) -> Vec<f64> {
    let Some(at) = wav.windows(4).position(|name| name == b"data") else {
        return Vec::new();
    };
    wav.get(at + 8..)
        .unwrap_or_default()
        .as_chunks()
        .0
        .iter()
        .map(|sample| f64::from(i16::from_le_bytes(*sample)) / 32768.0)
        .collect()
}

/// What one hit sounds like.
fn voice(sound: Sound, hit: Hit, volume: f64) -> Vec<f64> {
    let (pitch, varied) = variation(hit.index);
    let level = volume.min(1.0) * sound.level() * varied;
    if let Some(wav) = sound.recording(hit.release) {
        let recorded = samples(wav);
        let count = (recorded.len() as f64 / pitch) as usize;
        return (0..count)
            .map(|index| {
                let at = index as f64 * pitch;
                let (first, part) = (at as usize, at.fract());
                let one = recorded.get(first).copied().unwrap_or(0.0);
                let next = recorded.get(first + 1).copied().unwrap_or(0.0);
                (one + (next - one) * part) * level
            })
            .collect();
    }
    let (layers, quieter, higher) = match sound {
        Sound::Soft => (&SOFT, 0.32, 1.12),
        _ => (&TRACKPAD, 0.55, 1.18),
    };
    let (gain, pitch) = if hit.release {
        (level * quieter, pitch * higher)
    } else {
        (level, pitch)
    };
    let mut out: Vec<f64> = Vec::new();
    for layer in layers {
        let (tau, tail) = match layer {
            Layer::Noise { tau, .. } => (*tau, 0.01),
            Layer::Tone { tau, .. } => (*tau, 0.02),
        };
        let count = ((tau * 8.0 + tail) * RATE) as usize;
        out.resize(out.len().max(count), 0.0);
        match layer {
            Layer::Noise {
                high_pass,
                low_pass,
                tau,
                gain: own,
            } => {
                let mut random = random(1337);
                // A different piece of the same noise for each click.
                let skip = (hit.index as f64 * 0.0137) % 0.04;
                for _ in 0..(skip * RATE) as usize {
                    random();
                }
                let (mut high, mut low) =
                    (Filter::new(*high_pass, true), Filter::new(*low_pass, false));
                for (index, sample) in out[..count].iter_mut().enumerate() {
                    let noise = low.step(high.step(random() * 2.0 - 1.0));
                    *sample += noise * own * gain * decay(index as f64 / RATE, 0.0003, *tau);
                }
            }
            Layer::Tone {
                from,
                to,
                tau,
                gain: own,
                attack,
            } => {
                let mut phase = 0.0;
                for (index, sample) in out[..count].iter_mut().enumerate() {
                    let since = index as f64 / RATE;
                    let frequency = match to {
                        Some((to, sweep)) => from * (to / from).powf((since / sweep).min(1.0)),
                        None => *from,
                    };
                    *sample += f64::sin(phase) * own * gain * decay(since, *attack, *tau);
                    phase += TAU * frequency * pitch / RATE;
                }
            }
        }
    }
    out
}

/// All the hits of a video of `length` seconds, as a WAV file.
pub fn wav(sound: Sound, hits: &[Hit], volume: f64, length: f64) -> Vec<u8> {
    let count = (length.max(0.0) * RATE).ceil() as usize;
    let mut track = vec![0.0; count];
    for hit in hits.iter().filter(|hit| hit.t >= 0.0 && hit.t <= length) {
        let start = (hit.t * RATE) as usize;
        for (sample, heard) in track[start.min(count)..]
            .iter_mut()
            .zip(voice(sound, *hit, volume))
        {
            *sample += heard;
        }
    }
    let data = count * 2;
    let mut out = Vec::with_capacity(data + 44);
    out.extend(b"RIFF");
    out.extend((data as u32 + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    // PCM, one channel.
    out.extend([1, 0, 1, 0]);
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((data as u32).to_le_bytes());
    for sample in track {
        out.extend(((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOUNDS: [Sound; 4] = [Sound::Mouse, Sound::Mouse2, Sound::Soft, Sound::Trackpad];

    fn peak(samples: &[f64]) -> f64 {
        samples
            .iter()
            .fold(0.0, |most, sample| most.max(sample.abs()))
    }

    #[test]
    fn a_click_is_heard_when_it_is_made_and_let_go() {
        let hits = hits(
            &[1.0, 2.0],
            &[(1.0, true), (1.2, false), (2.0, true), (2.01, false)],
        );
        let heard: Vec<_> = hits.iter().map(|hit| (hit.t, hit.release)).collect();
        // The second is a tap, too short to be heard to end.
        assert_eq!(heard, [(1.0, false), (1.2, true), (2.0, false)]);
    }

    #[test]
    fn every_sound_is_as_loud_as_it_should_be_and_dies_away() {
        for sound in SOUNDS {
            let hit = |release| Hit {
                t: 0.0,
                release,
                index: 0,
            };
            let press = voice(sound, hit(false), 1.0);
            // About -4 dB at full volume.
            let loudest = peak(&press);
            assert!(loudest > 0.25 && loudest < 0.95, "{sound:?} {loudest}");
            assert!(press[press.len() - 1].abs() < 0.02, "{sound:?}");
            assert!(peak(&voice(sound, hit(true), 1.0)) > 0.02, "{sound:?}");
            assert!(peak(&voice(sound, hit(false), 0.1)) < loudest / 5.0);
        }
    }

    #[test]
    fn the_track_is_as_long_as_the_video() {
        let hits = [Hit {
            t: 0.5,
            release: false,
            index: 0,
        }];
        let wav = wav(Sound::Soft, &hits, 1.0, 1.0);
        assert_eq!(wav.len(), 44 + 48_000 * 2);
        let track = samples(&wav);
        assert_eq!(peak(&track[..24_000]), 0.0);
        assert!(peak(&track[24_000..25_000]) > 0.1);
    }

    #[test]
    fn it_varies_as_the_editor_does() {
        let mut first = random(17);
        assert!((first() - EDITOR).abs() < 1e-12);
        assert_ne!(variation(0), variation(1));
    }

    const EDITOR: f64 = 0.6771502960473299;
}
