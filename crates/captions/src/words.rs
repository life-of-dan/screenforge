//! From the engine's tokens to captions: words, when each is said, and the lines they make.

use serde::{Deserialize, Serialize};

use crate::protocol::{RATE, Segment};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

/// A line of captions, as projects store it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<Word>,
}

/// Captions of what was said. `stamp` makes their ids new ones.
pub fn captions(segments: &[Segment], samples: &[f32], language: &str, stamp: u64) -> Vec<Caption> {
    let voice = Voice::listen(samples);
    let mut words = Vec::new();
    for segment in segments {
        let mut said = join(segment, language);
        // Whisper invents speech in silence.
        if said.is_empty() || !voice.heard_between(segment.start, segment.end) {
            continue;
        }
        let floor = words.last().map_or(0.0, |word: &Word| word.end);
        place(&mut said, floor, &voice);
        for word in &mut said {
            word.start = (word.start * 1000.0).round() / 1000.0;
            word.end = (word.end * 1000.0).round() / 1000.0;
        }
        words.append(&mut said);
    }
    lines(words, stamp)
}

/// The words of a segment, each ending where its last spoken token does.
fn join(segment: &Segment, language: &str) -> Vec<Word> {
    // These languages put no spaces between words.
    let unspaced = matches!(language, "zh" | "ja" | "th" | "lo" | "my" | "yue");
    let mut words: Vec<(Vec<u8>, f64)> = Vec::new();
    for token in &segment.tokens {
        let whole = words
            .last()
            .is_none_or(|(bytes, _)| std::str::from_utf8(bytes).is_ok());
        let starts = words.is_empty()
            || token.bytes.first() == Some(&b' ')
            || (unspaced && whole && is_spoken(&token.bytes));
        if starts {
            words.push((token.bytes.clone(), token.end));
        } else if let Some((bytes, end)) = words.last_mut() {
            bytes.extend_from_slice(&token.bytes);
            // A comma is aligned somewhere in the pause after the word.
            if is_spoken(&token.bytes) {
                *end = token.end;
            }
        }
    }
    let mut joined: Vec<Word> = Vec::new();
    for (bytes, end) in words {
        let text = String::from_utf8_lossy(&bytes).trim().to_owned();
        if text.is_empty() {
            continue;
        }
        match joined.last_mut() {
            // A dash on its own belongs to the word before it.
            Some(before) if !text.chars().any(char::is_alphanumeric) => {
                before.word.push(' ');
                before.word.push_str(&text);
            }
            _ => joined.push(Word {
                word: text,
                start: end,
                end,
            }),
        }
    }
    joined
}

fn is_spoken(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(bytes)
        .chars()
        .any(char::is_alphanumeric)
}

/// Ends closer than this were not told apart.
const SAME: f64 = 0.05;

/// Gives words, which have only their ends, their starts; moves both to where the sound is.
fn place(words: &mut [Word], floor: f64, voice: &Voice) {
    let mut from = floor;
    let mut at = 0;
    while at < words.len() {
        let end = words[at].end.max(from);
        let mut until = at + 1;
        while until < words.len() && words[until].end - end < SAME {
            until += 1;
        }
        let end = voice.until_pause(end, words.get(until).map(|next| next.end));
        let group = &mut words[at..until];
        // Someone who stopped to think was not drawing the word out.
        let longest: f64 = group
            .iter()
            .map(|word| 0.4 + 0.12 * word.word.chars().count() as f64)
            .sum();
        let start = voice.next_sound(from.max(end - longest), end);
        divide(group, start, end, voice);
        from = end;
        at = until;
    }
}

/// Shares `start` to `end` between words, at the quietest moments near where their lengths say.
fn divide(words: &mut [Word], start: f64, end: f64, voice: &Voice) {
    let letters: usize = words.iter().map(|word| word.word.chars().count()).sum();
    let span = end - start;
    let reach = span / words.len() as f64 * 0.4;
    let mut at = start;
    let mut before = 0;
    let last = words.len() - 1;
    for (index, word) in words.iter_mut().enumerate() {
        before += word.word.chars().count();
        let to = if index == last {
            end
        } else {
            let guess = start + span * before as f64 / letters.max(1) as f64;
            voice
                .quietest((guess - reach).max(at), (guess + reach).min(end))
                .max(at)
        };
        word.start = voice.next_sound(at, to);
        word.end = voice.last_sound(word.start, to);
        at = to;
    }
}

/// How loud the recording is, every 10 ms.
struct Voice {
    level: Vec<f32>,
    /// What counts as sound.
    threshold: f32,
}

const STEP: f64 = 0.01;

impl Voice {
    fn listen(samples: &[f32]) -> Self {
        let size = (RATE as f64 * STEP) as usize;
        let level: Vec<f32> = samples
            .chunks(size)
            .map(|chunk| {
                let power = chunk.iter().map(|x| x * x).sum::<f32>() / chunk.len() as f32;
                10.0 * (power + 1e-10).log10()
            })
            .collect();
        // Where the recording had not started or was muted tells nothing of the room.
        let mut sorted: Vec<f32> = level
            .iter()
            .copied()
            .filter(|level| *level > -75.0)
            .collect();
        sorted.sort_by(f32::total_cmp);
        let at = |part: f64| {
            sorted
                .get((sorted.len() as f64 * part) as usize)
                .copied()
                .unwrap_or(-100.0)
        };
        let (quiet, loud) = (at(0.1), at(0.98));
        Self {
            // Between the room and the voice, well under the voice in a silent room.
            threshold: (quiet + (loud - quiet) * 0.15).max(loud - 40.0),
            level,
        }
    }

    fn index(time: f64) -> usize {
        (time / STEP).round().max(0.0) as usize
    }

    fn loud(&self, index: usize) -> bool {
        self.level
            .get(index)
            .is_some_and(|level| *level > self.threshold)
    }

    fn heard_between(&self, start: f64, end: f64) -> bool {
        (Self::index(start)..Self::index(end)).any(|index| self.loud(index))
    }

    /// The first moment of sound from `start`; `start` when there is none before `end`.
    fn next_sound(&self, start: f64, end: f64) -> f64 {
        let first = Self::index(start);
        (first..Self::index(end))
            .find(|index| self.loud(*index))
            .filter(|index| *index > first)
            .map_or(start, |index| index as f64 * STEP)
    }

    /// The last moment of sound before `end`; `end` when there is none from `start`.
    fn last_sound(&self, start: f64, end: f64) -> f64 {
        let last = Self::index(end);
        (Self::index(start)..last)
            .rev()
            .find(|index| self.loud(*index))
            .filter(|index| index + 1 < last)
            .map_or(end, |index| (index + 1) as f64 * STEP)
    }

    /// Where the word ending near `end` falls silent, if that is before the next word.
    fn until_pause(&self, end: f64, next: Option<f64>) -> f64 {
        let from = Self::index(end);
        if !self.loud(from) {
            return end;
        }
        let stop = (from..self.level.len())
            .find(|index| !self.loud(*index))
            .unwrap_or(self.level.len());
        let silence = (stop..self.level.len())
            .find(|index| self.loud(*index))
            .unwrap_or(self.level.len())
            - stop;
        let stops = stop as f64 * STEP;
        // A breath between syllables is short: only a real pause explains a long tail.
        let tail = if silence >= 20 { 0.4 } else { 0.1 };
        if stops - end > tail || next.is_some_and(|next| next < stops + 0.08) {
            return end;
        }
        stops
    }

    fn quietest(&self, start: f64, end: f64) -> f64 {
        (Self::index(start)..Self::index(end))
            .filter_map(|index| self.level.get(index).map(|level| (index, *level)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(start, |(index, _)| index as f64 * STEP)
    }
}

/// Lines end with a sentence, before a pause, or when they get long.
fn lines(words: Vec<Word>, stamp: u64) -> Vec<Caption> {
    let mut captions: Vec<Caption> = Vec::new();
    let mut line: Vec<Word> = Vec::new();
    let mut words = words.into_iter().peekable();
    while let Some(word) = words.next() {
        line.push(word);
        let (first, last) = (&line[0], &line[line.len() - 1]);
        let ends = last.word.ends_with(['.', '!', '?', '。', '！', '？']);
        let pause = words.peek().is_some_and(|next| next.start - last.end > 1.0);
        let long = last.end - first.start > 7.0 || line.len() >= 12;
        if ends || pause || long || words.peek().is_none() {
            captions.push(Caption {
                id: format!("seg-{stamp}-{}", captions.len()),
                start: first.start,
                end: last.end,
                text: line
                    .iter()
                    .map(|word| word.word.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                words: std::mem::take(&mut line),
            });
        }
    }
    captions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Token;

    /// A quiet room with a tone in each of these spans.
    fn sound(seconds: f64, spans: &[(f64, f64)]) -> Vec<f32> {
        (0..(seconds * RATE as f64) as usize)
            .map(|index| {
                let time = index as f64 / RATE as f64;
                let loud = spans.iter().any(|(from, to)| time >= *from && time < *to);
                let wave = (time * 1400.0).sin() as f32;
                wave * if loud { 0.3 } else { 0.001 }
            })
            .collect()
    }

    fn segment(start: f64, end: f64, tokens: &[(&str, f64)]) -> Segment {
        Segment {
            start,
            end,
            tokens: tokens
                .iter()
                .map(|(text, end)| Token {
                    bytes: text.as_bytes().to_vec(),
                    end: *end,
                })
                .collect(),
        }
    }

    fn times(captions: &[Caption]) -> Vec<(String, f64, f64)> {
        let round = |time: f64| (time * 100.0).round() / 100.0;
        captions
            .iter()
            .flat_map(|caption| &caption.words)
            .map(|word| (word.word.clone(), round(word.start), round(word.end)))
            .collect()
    }

    fn near(found: &[(String, f64, f64)], wanted: &[(&str, f64, f64)]) {
        assert_eq!(found.len(), wanted.len(), "{found:?}");
        for (found, wanted) in found.iter().zip(wanted) {
            assert_eq!(found.0, wanted.0);
            assert!(
                (found.1 - wanted.1).abs() < 0.03 && (found.2 - wanted.2).abs() < 0.03,
                "{found:?} is not {wanted:?}"
            );
        }
    }

    #[test]
    fn tokens_make_words_and_punctuation_does_not_move_them() {
        let voice = sound(3.0, &[(0.2, 0.5), (0.6, 1.0)]);
        let said = segment(
            0.0,
            3.0,
            &[(" He", 0.3), ("llo", 0.48), (",", 2.5), (" you", 0.98)],
        );
        let captions = captions(&[said], &voice, "en", 7);
        near(
            &times(&captions),
            &[("Hello,", 0.2, 0.5), ("you", 0.6, 1.0)],
        );
        assert_eq!(captions[0].text, "Hello, you");
        assert_eq!(captions[0].id, "seg-7-0");
    }

    #[test]
    fn a_word_starts_with_its_sound_and_ends_with_it() {
        let voice = sound(4.0, &[(0.3, 0.6), (2.0, 2.5)]);
        // The second word's end was found 0.3 s early, the first one's 0.2 s late.
        let said = segment(0.0, 4.0, &[(" one", 0.8), (" two", 2.2)]);
        near(
            &times(&captions(&[said], &voice, "en", 0)),
            &[("one", 0.3, 0.6), ("two", 2.0, 2.5)],
        );
    }

    #[test]
    fn silence_before_the_recording_is_not_the_room() {
        // Nothing at all for 3 s, then a noisy room.
        let mut voice = vec![0.0; 3 * RATE];
        voice.extend(sound(4.0, &[(0.3, 0.6)]).iter().map(|sample| sample * 10.0));
        let said = segment(3.0, 5.0, &[(" one", 3.5)]);
        near(
            &times(&captions(&[said], &voice, "en", 0)),
            &[("one", 3.3, 3.6)],
        );
    }

    #[test]
    fn words_that_were_not_told_apart_share_the_sound() {
        let voice = sound(5.0, &[(3.2, 3.6), (4.0, 4.3)]);
        let said = segment(3.0, 5.0, &[(" ask", 4.2), (" not", 4.2)]);
        near(
            &times(&captions(&[said], &voice, "en", 0)),
            &[("ask", 3.2, 3.6), ("not", 4.0, 4.3)],
        );
    }

    #[test]
    fn speech_found_in_silence_is_left_out() {
        let voice = sound(6.0, &[(0.2, 0.8)]);
        let captions = captions(
            &[
                segment(0.0, 1.0, &[(" Hello.", 0.8)]),
                segment(3.0, 5.0, &[(" Thank", 4.0), (" you.", 4.5)]),
            ],
            &voice,
            "en",
            0,
        );
        assert_eq!(times(&captions).len(), 1);
        assert!(super::captions(&[segment(0.0, 1.0, &[(" a", 0.5)])], &[], "en", 0).is_empty());
    }

    #[test]
    fn no_word_lasts_as_long_as_the_pause_before_it() {
        // Music under everything: there is no silence to go by.
        let voice = sound(12.0, &[(0.0, 12.0)]);
        let said = segment(0.0, 12.0, &[(" one", 0.5), (" two", 10.0)]);
        let found = times(&captions(&[said], &voice, "en", 0));
        assert!(found[1].1 > 9.0, "{found:?}");
    }

    #[test]
    fn a_character_split_over_tokens_is_put_together() {
        let bytes = "é".as_bytes();
        let said = Segment {
            start: 0.0,
            end: 1.0,
            tokens: vec![
                Token {
                    bytes: b" caf".to_vec(),
                    end: 0.3,
                },
                Token {
                    bytes: bytes[..1].to_vec(),
                    end: 0.4,
                },
                Token {
                    bytes: bytes[1..].to_vec(),
                    end: 0.4,
                },
            ],
        };
        let found = captions(&[said], &sound(1.0, &[(0.1, 0.5)]), "fr", 0);
        assert_eq!(found[0].text, "café");
    }

    #[test]
    fn languages_without_spaces_are_split_by_token() {
        let said = segment(0.0, 1.0, &[("你", 0.2), ("好", 0.4), ("。", 0.9)]);
        let found = captions(&[said], &sound(1.0, &[(0.0, 0.5)]), "zh", 0);
        let words: Vec<_> = found[0].words.iter().map(|w| w.word.as_str()).collect();
        assert_eq!(words, ["你", "好。"]);
    }

    #[test]
    fn lines_end_where_the_app_ends_them() {
        let word = |text: &str, start: f64| Word {
            word: text.into(),
            start,
            end: start + 0.3,
        };
        let count = |words: Vec<Word>| {
            lines(words, 0)
                .iter()
                .map(|line| line.words.len())
                .collect::<Vec<_>>()
        };
        assert_eq!(count(vec![word("A.", 0.0), word("b", 0.4)]), [1, 1]);
        assert_eq!(count(vec![word("a", 0.0), word("b", 2.0)]), [1, 1]);
        let many = (0..14).map(|n| word("w", f64::from(n) * 0.4)).collect();
        assert_eq!(count(many), [12, 2]);
        assert!(count(Vec::new()).is_empty());
    }
}
