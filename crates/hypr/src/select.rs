//! What can be recorded, without a share dialog: every monitor, and every window in view.

use serde::Serialize;

use crate::model::{Monitor, Point, Rect, Window};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    #[serde(rename_all = "camelCase")]
    Monitor {
        name: String,
        label: String,
        area: Rect,
        refresh_rate: f64,
        focused: bool,
    },
    #[serde(rename_all = "camelCase")]
    Window {
        address: String,
        stable_id: String,
        app: String,
        title: String,
        /// Where it is, cut off at its monitor's edges.
        area: Rect,
        monitor: String,
    },
}

/// Windows a person would never record, by class: Screenforge's own.
fn is_ours(window: &Window, own_pid: i64) -> bool {
    window.pid == own_pid || window.class.eq_ignore_ascii_case("screenforge")
}

/// The windows on screen, topmost first.
fn visible<'a>(
    windows: &'a [Window],
    monitors: &'a [Monitor],
    own_pid: i64,
) -> Vec<(&'a Window, &'a Monitor, Rect)> {
    let mut seen: Vec<_> = windows
        .iter()
        .filter(|window| window.mapped && !window.hidden && !is_ours(window, own_pid))
        .filter_map(|window| {
            let monitor = monitors
                .iter()
                .find(|monitor| monitor.id == window.monitor)?;
            if !window.pinned && !monitor.shows(&window.workspace) {
                return None;
            }
            let area = window.area().intersection(&monitor.area())?;
            Some((window, monitor, area))
        })
        .collect();
    // How Hyprland stacks them: a special workspace over the rest, then pinned, then fullscreen,
    // then floating; within a layer the last focused is on top.
    seen.sort_by_key(|(window, _, _)| {
        let special = window.workspace.is_special();
        (
            std::cmp::Reverse((
                special,
                window.pinned,
                window.fullscreen > 0,
                window.floating,
            )),
            window.focus_history,
        )
    });
    seen
}

/// Everything that can be recorded: the focused monitor first, then windows, topmost first.
pub fn targets(monitors: &[Monitor], windows: &[Window], own_pid: i64) -> Vec<Target> {
    let mut sorted: Vec<_> = monitors.iter().collect();
    sorted.sort_by_key(|monitor| (!monitor.focused, monitor.id));
    let screens = sorted.into_iter().map(|monitor| Target::Monitor {
        name: monitor.name.clone(),
        label: if monitor.description.is_empty() {
            monitor.name.clone()
        } else {
            monitor.description.clone()
        },
        area: monitor.area(),
        refresh_rate: monitor.refresh_rate,
        focused: monitor.focused,
    });
    let open = visible(windows, monitors, own_pid);
    screens
        .chain(
            open.into_iter()
                .map(|(window, monitor, area)| target(window, monitor, area)),
        )
        .collect()
}

/// The window a click at `point` would reach.
pub fn window_at(
    point: Point,
    monitors: &[Monitor],
    windows: &[Window],
    own_pid: i64,
) -> Option<Target> {
    visible(windows, monitors, own_pid)
        .into_iter()
        .find(|(_, _, area)| area.contains(point))
        .map(|(window, monitor, area)| target(window, monitor, area))
}

fn target(window: &Window, monitor: &Monitor, area: Rect) -> Target {
    Target::Window {
        address: window.address.clone(),
        stable_id: window.stable_id.clone(),
        app: window.class.clone(),
        title: window.title.clone(),
        area,
        monitor: monitor.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn monitors() -> Vec<Monitor> {
        serde_json::from_value(json!([
            { "id": 0, "name": "HDMI-A-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1,
              "focused": false, "activeWorkspace": { "id": 1 }, "specialWorkspace": { "id": 0 } },
            { "id": 2, "name": "DP-3", "description": "Acme 144", "x": 1920, "y": 0, "width": 3840,
              "height": 2160, "scale": 2, "refreshRate": 143.98, "focused": true,
              "activeWorkspace": { "id": 4 }, "specialWorkspace": { "id": -98 } },
        ]))
        .unwrap()
    }

    fn window(
        address: &str,
        workspace: i64,
        monitor: i64,
        area: [f64; 4],
        more: serde_json::Value,
    ) -> Window {
        let mut value = json!({
            "address": address, "class": "app", "title": address, "at": [area[0], area[1]],
            "size": [area[2], area[3]], "workspace": { "id": workspace }, "monitor": monitor,
            "mapped": true, "focusHistoryID": 5
        });
        for (key, item) in more.as_object().unwrap() {
            value[key] = item.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn addresses(targets: Vec<Target>) -> Vec<String> {
        targets
            .into_iter()
            .filter_map(|target| match target {
                Target::Window { address, .. } => Some(address),
                Target::Monitor { .. } => None,
            })
            .collect()
    }

    #[test]
    fn lists_only_what_is_on_screen() {
        let full = [0.0, 0.0, 1920.0, 1080.0];
        let windows = [
            window("shown", 1, 0, full, json!({})),
            window("other workspace", 2, 0, full, json!({})),
            window("hidden", 1, 0, full, json!({ "hidden": true })),
            window("unmapped", 1, 0, full, json!({ "mapped": false })),
            window("ours", 1, 0, full, json!({ "class": "Screenforge" })),
            window("our process", 1, 0, full, json!({ "pid": 42 })),
            window("off screen", 1, 0, [5000.0, 0.0, 100.0, 100.0], json!({})),
            window("pinned", 2, 0, full, json!({ "pinned": true })),
        ];
        assert_eq!(
            addresses(targets(&monitors(), &windows, 42)),
            ["pinned", "shown"]
        );
    }

    #[test]
    fn the_focused_monitor_comes_first() {
        let list = targets(&monitors(), &[], 1);
        assert!(matches!(&list[0], Target::Monitor { label, .. } if label == "Acme 144"));
    }

    #[test]
    fn picks_the_window_on_top() {
        let windows = [
            window(
                "tiled",
                4,
                2,
                [1920.0, 0.0, 1920.0, 1080.0],
                json!({ "focusHistoryID": 0 }),
            ),
            window(
                "floating",
                4,
                2,
                [2000.0, 100.0, 400.0, 300.0],
                json!({ "floating": true }),
            ),
            window("special", -98, 2, [2100.0, 150.0, 50.0, 50.0], json!({})),
        ];
        let at = |x, y| match window_at(Point { x, y }, &monitors(), &windows, 1) {
            Some(Target::Window { title, .. }) => title,
            _ => String::new(),
        };
        assert_eq!(at(2050.0, 120.0), "floating");
        assert_eq!(at(2120.0, 160.0), "special");
        assert_eq!(at(3000.0, 900.0), "tiled");
        assert_eq!(at(10.0, 10.0), "");
    }

    #[test]
    fn a_window_is_cut_off_at_its_monitor() {
        let windows = [window("wide", 1, 0, [-100.0, 0.0, 500.0, 400.0], json!({}))];
        let Some(Target::Window { area, .. }) =
            window_at(Point { x: 10.0, y: 10.0 }, &monitors(), &windows, 1)
        else {
            panic!("no window");
        };
        assert_eq!(
            area,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 400.0
            }
        );
    }

    #[test]
    fn scale_and_rotation_shape_a_monitor() {
        assert_eq!(
            monitors()[1].area(),
            Rect {
                x: 1920.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0
            }
        );
        let mut turned = monitors().remove(1);
        turned.transform = 1;
        assert_eq!(turned.area().width, 1080.0);
    }

    /// As Hyprland 0.57.2 answers: special workspaces have no number.
    #[test]
    fn reads_what_hyprland_057_answers() {
        let normal = json!({ "address": "1", "id": 1, "type": "normal", "name": "1" });
        let scratch = json!({ "address": "s", "type": "special", "name": "special:magic" });
        let none = json!({ "address": "", "type": "", "name": "" });
        let monitor = |special: &serde_json::Value| -> Vec<Monitor> {
            serde_json::from_value(json!([{
                "id": 0, "name": "HDMI-A-1", "x": 0, "y": 0, "width": 1920, "height": 1080,
                "scale": 1, "activeWorkspace": normal, "specialWorkspace": special
            }]))
            .unwrap()
        };
        let full = [0.0, 0.0, 1920.0, 1080.0];
        let windows = [
            window(
                "normal",
                1,
                0,
                full,
                json!({ "workspace": normal, "focusHistoryID": 0 }),
            ),
            window("scratch", 1, 0, full, json!({ "workspace": scratch })),
        ];
        assert_eq!(
            addresses(targets(&monitor(&scratch), &windows, 1)),
            ["scratch", "normal"]
        );
        assert_eq!(addresses(targets(&monitor(&none), &windows, 1)), ["normal"]);
    }
}
