//! The keyboard overlay: a port of `src/lib/effects/keyboard`.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use anyhow::Result;
use screenforge_core::project::Project;
use screenforge_core::timeline::timeline_at;
use serde_json::{Value, json};

use crate::ink::{Bitmap, Layer};
use crate::layout::Rect;
use crate::motion::clamp;
use crate::scene::color;
use crate::text::{Face, Pen, width};

const MIN_VISIBLE: f64 = 1.1;
const RELEASE_TAIL: f64 = 0.55;
const RAPID: f64 = 0.9;
const FADE_IN: f64 = 0.18;
const FADE_OUT: f64 = 0.22;

#[derive(Debug, Clone, PartialEq)]
struct Key {
    t: f64,
    down: bool,
    category: String,
    label: Option<String>,
    modifiers: [bool; 4],
    repeat: bool,
}

/// Keys pressed together, and how long they show.
#[derive(Debug, Clone, PartialEq)]
struct Combo {
    start: f64,
    end: f64,
    keys: Vec<String>,
    modifiers_only: bool,
    pulses: Vec<f64>,
}

const MODIFIERS: [(&str, &str); 4] = [
    ("meta", "\u{2318}"),
    ("ctrl", "\u{2303}"),
    ("alt", "\u{2325}"),
    ("shift", "\u{21e7}"),
];
const MODIFIER_NAMES: [&str; 15] = [
    "Cmd", "Command", "Meta", "Super", "\u{2318}", "Ctrl", "Control", "\u{2303}", "Alt", "Option",
    "AltGr", "\u{2325}", "Shift", "\u{21e7}", "Win",
];

fn modifier_sign(label: &str) -> &str {
    match label {
        "Cmd" | "Command" | "Meta" | "Super" => "\u{2318}",
        "Ctrl" | "Control" => "\u{2303}",
        "Alt" | "Option" => "\u{2325}",
        "Shift" => "\u{21e7}",
        other => other,
    }
}

fn key_sign(label: &str) -> &str {
    match label {
        "Tab" => "\u{21e5}",
        "Return" | "Enter" => "\u{21b5}",
        "Escape" | "Esc" => "\u{238b}",
        "Space" | " " => "\u{23b5}",
        "Backspace" => "\u{232b}",
        "Delete" => "\u{2326}",
        "ArrowUp" | "Up" => "\u{2191}",
        "ArrowDown" | "Down" => "\u{2193}",
        "ArrowLeft" | "Left" => "\u{2190}",
        "ArrowRight" | "Right" => "\u{2192}",
        "PageUp" => "\u{21de}",
        "PageDown" => "\u{21df}",
        "Home" => "\u{2196}",
        "End" => "\u{2198}",
        "CapsLock" => "\u{21ea}",
        other => other,
    }
}

/// Each once, in the order they come.
fn merged(groups: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    groups
        .into_iter()
        .map(|label| modifier_sign(&label).to_owned())
        .filter(|label| seen.insert(label.clone()))
        .collect()
}

impl Key {
    fn read(event: &screenforge_core::project::InputEvent, started: f64) -> Option<Self> {
        let down = match event.kind.as_str() {
            "keydown" => true,
            "keyup" => false,
            _ => return None,
        };
        let t = (event.timestamp - started) / 1000.0;
        let held = event.extra.get("modifiers");
        (t >= 0.0).then(|| Self {
            t,
            down,
            category: event
                .extra
                .get("keyCategory")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
            label: event
                .extra
                .get("keyLabel")
                .and_then(Value::as_str)
                .filter(|label| !label.is_empty())
                .map(|label| label.trim().to_owned()),
            modifiers: MODIFIERS
                .map(|(name, _)| held.is_some_and(|held| held[name] == json!(true))),
            repeat: event.extra.get("repeat") == Some(&json!(true)),
        })
    }

    fn modifier_signs(&self) -> impl Iterator<Item = String> + '_ {
        MODIFIERS
            .iter()
            .zip(self.modifiers)
            .filter(|(_, held)| *held)
            .map(|((_, sign), _)| (*sign).to_owned())
    }

    fn is_modifier(&self) -> bool {
        self.category == "modifier"
    }

    /// The modifiers held, with itself when it is one.
    fn held(&self) -> Vec<String> {
        let own = self.label.clone().filter(|_| self.is_modifier());
        merged(self.modifier_signs().chain(own))
    }

    fn combo(&self, active: &[String]) -> Option<(Vec<String>, bool)> {
        let modifiers = merged(active.iter().cloned().chain(self.modifier_signs()));
        if self.is_modifier() {
            let keys = if modifiers.is_empty() {
                vec![modifier_sign(self.label.as_deref()?).to_owned()]
            } else {
                modifiers
            };
            let only_shift = keys.iter().all(|key| key == "\u{21e7}");
            return (!only_shift).then_some((keys, true));
        }
        let label = self.label.as_deref()?;
        let [meta, ctrl, alt, shift] = self.modifiers;
        let commands = meta || ctrl || alt;
        let writes_nothing = matches!(
            self.category.as_str(),
            "whitespace" | "enter" | "delete" | "navigation" | "system"
        );
        let shown = self.category == "shortcut"
            || writes_nothing && (commands || shift)
            || self.category == "character" && commands;
        if !shown {
            return None;
        }
        let mut keys = modifiers;
        if !MODIFIER_NAMES.contains(&label) && !keys.iter().any(|key| key == label) {
            keys.push(key_sign(label).to_owned());
        }
        (!keys.is_empty()).then_some((keys, false))
    }
}

/// The app's own shortcuts, which are never shown.
fn is_own(keys: &[String]) -> bool {
    let set: BTreeSet<&str> = keys.iter().map(String::as_str).collect();
    [
        ["\u{2318}", "\u{2325}", "["],
        ["\u{2318}", "\u{2325}", "]"],
        ["\u{2303}", "\u{2325}", "["],
        ["\u{2303}", "\u{2325}", "]"],
    ]
    .iter()
    .any(|own| set == own.iter().copied().collect())
}

fn combos(keys: &[Key]) -> Vec<Combo> {
    let mut out: Vec<Combo> = Vec::new();
    let mut active: Vec<String> = Vec::new();
    let includes = |keys: &[String], some: &[String]| {
        !some.is_empty() && some.iter().all(|key| keys.contains(key))
    };
    for (index, key) in keys.iter().enumerate() {
        if !key.down {
            if key.is_modifier() {
                let gone = key.held();
                active.retain(|label| !gone.contains(label));
            }
            continue;
        }
        if key.is_modifier() {
            for label in key.held() {
                if !active.contains(&label) {
                    active.push(label);
                }
            }
        }
        if key.repeat {
            continue;
        }
        let Some((shown, modifiers_only)) = key.combo(&active) else {
            continue;
        };
        if is_own(&shown) {
            if out
                .last()
                .is_some_and(|last| last.modifiers_only && includes(&shown, &last.keys))
            {
                out.pop();
            }
            continue;
        }
        let released = keys[index + 1..]
            .iter()
            .find(|later| {
                !later.down
                    && match &key.label {
                        Some(label) => later.label.as_ref() == Some(label),
                        None => later.category == key.category,
                    }
            })
            .map_or(key.t, |later| later.t);
        let end = (key.t + MIN_VISIBLE).max(released + RELEASE_TAIL);
        if out.last().is_some_and(|last| {
            last.modifiers_only
                && !modifiers_only
                && key.t - last.start <= RAPID
                && includes(&shown, &last.keys)
        }) {
            out.pop();
        }
        if let Some(last) = out
            .last_mut()
            .filter(|last| last.keys == shown && key.t <= last.end + RAPID)
        {
            last.end = last.end.max(end);
            last.pulses.push(key.t);
            continue;
        }
        out.push(Combo {
            start: key.t,
            end,
            keys: shown,
            modifiers_only,
            pulses: Vec::new(),
        });
    }
    out
}

/// What shows at a time: which keys, how solid and how large.
fn state(combos: &[Combo], t: f64) -> Option<(&Combo, f64, f64)> {
    let index = combos
        .partition_point(|combo| combo.start <= t)
        .checked_sub(1)?;
    let combo = &combos[index];
    let next = combos
        .get(index + 1)
        .filter(|next| next.start > combo.end && next.start - combo.end <= RAPID);
    let hold = next.map_or(combo.end, |next| next.start);
    if t > hold + if next.is_some() { 0.0 } else { FADE_OUT } {
        return None;
    }
    let coming = clamp((t - combo.start) / FADE_IN, 0.0, 1.0);
    let going = if next.is_some() || t <= hold {
        1.0
    } else {
        clamp(1.0 - (t - hold) / FADE_OUT, 0.0, 1.0)
    };
    let opacity = coming.min(going);
    let eased = coming * (2.0 - coming);
    let pulse = combo
        .pulses
        .iter()
        .map(|at| (t - at) / 0.2)
        .filter(|part| *part > 0.0 && *part < 1.0)
        .map(|part| (part * std::f64::consts::PI).sin() * 0.05)
        .fold(0.0, f64::max);
    (opacity > 0.001).then_some((combo, opacity, 0.88 + 0.12 * eased + pulse))
}

pub struct Keyboard {
    combos: Vec<Combo>,
    size: f64,
    light: bool,
    opacity: f64,
    /// Captions below it push it up.
    captions: bool,
    content: Rect,
    pen: Option<Pen>,
    drawn: HashMap<Vec<String>, Arc<Drawn>>,
}

struct Drawn {
    picture: Arc<Bitmap>,
    /// Where the middle of the box is, in the picture and on the canvas.
    anchor: (f64, f64),
    at: (f64, f64),
}

impl Keyboard {
    /// None when the project shows none.
    pub fn read(project: &Project, content: Rect) -> Option<Self> {
        let settings = project.settings("keyboard")?;
        if settings["enabled"] != true {
            return None;
        }
        let mut keys: Vec<_> = project
            .result
            .mouse_data
            .iter()
            .filter_map(|event| Key::read(event, project.result.start_time))
            .collect();
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        let segments = project.segments();
        let mut combos: Vec<_> = combos(&keys)
            .into_iter()
            .filter_map(|combo| {
                let start = timeline_at(&segments, combo.start)?;
                let end = timeline_at(&segments, combo.end)?;
                (end > start).then(|| Combo {
                    start,
                    end,
                    pulses: combo
                        .pulses
                        .iter()
                        .filter_map(|at| timeline_at(&segments, *at))
                        .collect(),
                    ..combo
                })
            })
            .collect();
        if combos.is_empty() {
            return None;
        }
        combos.sort_by(|a, b| a.start.total_cmp(&b.start));
        let captions = project.settings("captions").is_some_and(|captions| {
            captions["captionsEnabled"] == true
                && captions["segments"]
                    .as_array()
                    .is_some_and(|all| !all.is_empty())
        });
        Some(Self {
            combos,
            size: match settings["size"].as_str() {
                Some("small") => 0.86,
                Some("large") => 1.18,
                _ => 1.0,
            },
            light: settings["background"] == "light",
            opacity: settings["opacity"].as_f64().unwrap_or(1.0),
            captions,
            content,
            pen: None,
            drawn: HashMap::new(),
        })
    }

    /// The overlay at a moment of the video.
    pub fn at(&mut self, t: f64) -> Result<Option<Layer>> {
        let Some((combo, opacity, scale)) = state(&self.combos, t) else {
            return Ok(None);
        };
        let keys = combo.keys.clone();
        let drawn = match self.drawn.get(&keys) {
            Some(drawn) => Arc::clone(drawn),
            None => {
                let drawn = Arc::new(self.draw(&keys)?);
                self.drawn.insert(keys, Arc::clone(&drawn));
                drawn
            }
        };
        let layer = Layer::turned(&drawn.picture, drawn.anchor, drawn.at, scale, 0.0);
        Ok(Some(layer.faded(clamp(opacity * self.opacity, 0.0, 1.0))))
    }

    fn draw(&mut self, keys: &[String]) -> Result<Drawn> {
        let height = self.content.height;
        let size = clamp(height * 0.03 * self.size, 16.0, 42.0);
        let gap = clamp(size * 0.45, 6.0, 12.0).round();
        let (pad_x, pad_y) = (
            clamp(size * 0.9, 18.0, 32.0).round(),
            clamp(size * 0.55, 10.0, 18.0).round(),
        );
        let pen = self.pen.get_or_insert_with(Pen::new);
        let face = Face::new("system-ui", 600);
        let shaped: Vec<_> = keys
            .iter()
            .map(|key| pen.shape(key, &face, size as f32))
            .collect();
        let widths: Vec<_> = shaped.iter().map(|text| width(text).ceil()).collect();
        let gaps = gap * (widths.len().saturating_sub(1)) as f64;
        let box_w = widths.iter().sum::<f64>() + gaps + pad_x * 2.0;
        let box_h = (size * 1.35).round() + pad_y * 2.0;
        let bump = if self.captions {
            let font = clamp(height * 0.035, 18.0, 48.0).round();
            let pad = (font * 0.45).round();
            (font * 1.4).round() + pad * 2.0 + clamp(height * 0.015, 8.0, 20.0).round()
        } else {
            0.0
        };
        let y = height - box_h - clamp(height * 0.06, 28.0, 72.0) - bump;

        let (panel, panel_alpha, edge, edge_alpha, ink, shadow_alpha, blur) = if self.light {
            ("#fbfbfa", 0.94, "#2f3437", 0.1, "#111111", 0.18, 20.0)
        } else {
            ("#0d1117", 0.97, "#fbfbfa", 0.14, "#ffffff", 0.44, 22.0)
        };
        // Room for the shadow, which reaches three times its deviation.
        let sigma = blur * 0.6;
        let room = (sigma * 3.0_f64).ceil() + 8.0;
        let content = format!(
            "<filter id='s' x='-100%' y='-100%' width='300%' height='300%'><feDropShadow dx='0' \
             dy='6' stdDeviation='{sigma}' flood-color='#000' flood-opacity='{shadow_alpha}'/>\
             </filter><g filter='url(#s)'><rect x='0' y='0' width='{box_w}' height='{box_h}' \
             rx='12' fill='{panel}' fill-opacity='{panel_alpha}' stroke='{edge}' \
             stroke-opacity='{edge_alpha}'/></g>"
        );
        let view = [-room, -room, box_w + room * 2.0, box_h + room * 2.0];
        let pixels = (view[2].ceil() as u32, view[3].ceil() as u32);
        let mut picture = Bitmap::of_svg(&content, view, pixels)?;
        let (up, down) = pen.reach(&face, size as f32);
        let baseline = room + box_h / 2.0 + (up - down) / 2.0;
        let [r, g, b] = color(ink);
        let mut x = room + pad_x;
        for (text, wide) in shaped.iter().zip(&widths) {
            let start = x + (wide - width(text)) / 2.0;
            let at = (start as f32, baseline as f32);
            pen.ink(text, at, [r, g, b, 1.0], &mut picture);
            x += wide + gap;
        }
        Ok(Drawn {
            picture: Arc::new(picture),
            anchor: (room + box_w / 2.0, room + box_h / 2.0),
            at: (
                self.content.x + self.content.width / 2.0,
                self.content.y + y + box_h / 2.0,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(events: &[(&str, f64, &str, &str, &[&str])], extra: Value) -> Project {
        let events: Vec<_> = events
            .iter()
            .map(|(kind, t, category, label, held)| {
                let mut event = json!({
                    "type": kind, "timestamp": 1000.0 + t * 1000.0, "keyCategory": category,
                    "modifiers": {}
                });
                if !label.is_empty() {
                    event["keyLabel"] = json!(label);
                }
                for name in *held {
                    event["modifiers"][*name] = json!(true);
                }
                event
            })
            .collect();
        let mut value = json!({
            "id": "p", "name": "p", "keyboard": { "enabled": true },
            "result": { "filePath": "/a", "duration": 10.0, "startTime": 1000,
                "mouseData": events }
        });
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    const CONTENT: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    fn shown(keyboard: &Keyboard) -> Vec<(String, f64, f64)> {
        keyboard
            .combos
            .iter()
            .map(|combo| (combo.keys.join(" "), combo.start, combo.end))
            .collect()
    }

    #[test]
    fn a_shortcut_replaces_the_modifier_that_began_it() {
        let project = project(
            &[
                ("keydown", 1.0, "modifier", "Ctrl", &["ctrl"]),
                ("keydown", 1.2, "shortcut", "C", &["ctrl"]),
                ("keyup", 1.3, "shortcut", "C", &["ctrl"]),
                ("keyup", 1.4, "modifier", "Ctrl", &[]),
            ],
            json!({}),
        );
        let keyboard = Keyboard::read(&project, CONTENT).unwrap();
        assert_eq!(
            shown(&keyboard),
            [("\u{2303} C".to_owned(), 1.2, 1.2 + 1.1)]
        );
    }

    #[test]
    fn typing_is_not_shown_and_the_same_keys_again_pulse() {
        let project = project(
            &[
                ("keydown", 0.5, "character", "", &[]),
                ("keydown", 1.0, "shortcut", "Z", &["ctrl"]),
                ("keydown", 1.5, "shortcut", "Z", &["ctrl"]),
            ],
            json!({}),
        );
        let keyboard = Keyboard::read(&project, CONTENT).unwrap();
        assert_eq!(shown(&keyboard).len(), 1);
        assert_eq!(keyboard.combos[0].pulses, [1.5]);
        assert!((keyboard.combos[0].end - 2.6).abs() < 1e-9);
    }

    #[test]
    fn it_fades_in_and_out() {
        let project = project(&[("keydown", 1.0, "system", "F5", &["ctrl"])], json!({}));
        let mut keyboard = Keyboard::read(&project, CONTENT).unwrap();
        let mut alpha = |t| keyboard.at(t).unwrap().map_or(0.0, |layer| layer.alpha);
        assert_eq!(alpha(0.9), 0.0);
        assert!((alpha(1.09) - 0.5).abs() < 0.01);
        assert_eq!(alpha(1.5), 1.0);
        assert!(alpha(2.2) < 1.0 && alpha(2.2) > 0.0);
        assert_eq!(alpha(2.4), 0.0);
    }

    #[test]
    fn it_is_where_the_cuts_put_it() {
        let cut = json!({ "mediaSegments": [
            { "id": "a", "timelineStart": 0, "timelineEnd": 4, "sourceStart": 4, "sourceEnd": 8 }
        ] });
        let events: &[(&str, f64, &str, &str, &[&str])] = &[
            ("keydown", 1.0, "shortcut", "A", &["ctrl"]),
            ("keydown", 5.0, "shortcut", "B", &["ctrl"]),
        ];
        let keyboard = Keyboard::read(&project(events, cut), CONTENT).unwrap();
        let shown = shown(&keyboard);
        assert_eq!((shown.len(), shown[0].1), (1, 1.0));
        assert!((shown[0].2 - 2.1).abs() < 1e-9);
    }

    #[test]
    fn projects_that_hide_it_or_have_no_keys_have_none() {
        let events: &[(&str, f64, &str, &str, &[&str])] =
            &[("keydown", 1.0, "shortcut", "A", &["ctrl"])];
        let off = project(events, json!({ "keyboard": { "enabled": false } }));
        assert!(Keyboard::read(&off, CONTENT).is_none());
        assert!(Keyboard::read(&project(&[], json!({})), CONTENT).is_none());
    }
}
