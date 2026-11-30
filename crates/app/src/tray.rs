//! The tray icon, and the menu to record from while the windows are hidden.

use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem};
use tauri::AppHandle;

use crate::actions::{self, Action};
use crate::router::Context;
use crate::state::{State, lock};

const ICON: &[u8] = include_bytes!("../../../src/assets/tray-icon-dark.png");
/// What panels draw icons at, at twice the size for sharp screens.
const SIDE: u32 = 44;
/// The accent color.
const DOT: [u8; 3] = [0xd4, 0x45, 0x23];

pub struct AppTray {
    app: AppHandle,
    state: Arc<State>,
    icon: Icon,
    recording_icon: Icon,
    recording: Option<Instant>,
}

impl AppTray {
    fn item(&self, label: &str, action: Action) -> MenuItem<Self> {
        let enabled = self.recording.is_none() || action == Action::Stop || action == Action::Quit;
        StandardItem {
            label: label.to_owned(),
            enabled,
            activate: Box::new(move |tray: &mut Self| {
                actions::run(tray.app.clone(), Arc::clone(&tray.state), action);
            }),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for AppTray {
    fn id(&self) -> String {
        "screenforge".to_owned()
    }

    fn title(&self) -> String {
        "Screenforge".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![match self.recording {
            Some(_) => self.recording_icon.clone(),
            None => self.icon.clone(),
        }]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: match self.recording {
                Some(since) => format!("Screenforge: recording {}", clock(since)),
                None => "Screenforge".to_owned(),
            },
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let action = match self.recording {
            Some(_) => Action::Stop,
            None => Action::Open,
        };
        actions::run(self.app.clone(), Arc::clone(&self.state), action);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        if self.recording.is_some() {
            items.push(self.item("Stop Recording (F9)", Action::Stop));
            items.push(MenuItem::Separator);
        }
        items.push(self.item("New Recording", Action::Record));
        items.push(self.item("Take Screenshot", Action::Screenshot));
        items.push(self.item("Import Video", Action::Import));
        items.push(self.item("Open Screenforge", Action::Open));
        items.push(MenuItem::Separator);
        items.push(self.item("Quit", Action::Quit));
        items
    }
}

fn clock(since: Instant) -> String {
    let seconds = since.elapsed().as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// Shows the icon. There may be no panel to show it in, which is not a fault.
pub fn start(app: &AppHandle, state: &Arc<State>) {
    let icon = match draw(None) {
        Ok(icon) => icon,
        Err(error) => {
            state.log.error(&format!("[tray] no icon: {error:#}"));
            return;
        }
    };
    let tray = AppTray {
        app: app.clone(),
        state: Arc::clone(state),
        recording_icon: draw(Some(DOT)).unwrap_or_else(|_| icon.clone()),
        icon,
        recording: None,
    };
    match tray.spawn() {
        Ok(handle) => *lock(&state.tray) = Some(handle),
        Err(error) => state.log.info(&format!("[tray] not shown: {error}")),
    }
}

/// Shows whether a recording is under way.
pub fn recording(context: &Context, under_way: bool) {
    let handle: Option<Handle<AppTray>> = lock(&context.state.tray).clone();
    if let Some(handle) = handle {
        let _ = handle.update(|tray| tray.recording = under_way.then(Instant::now));
    }
}

/// The icon in the middle of a square, with a dot in its corner.
fn draw(dot: Option<[u8; 3]>) -> Result<Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(ICON)).read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut pixels)?;
    anyhow::ensure!(
        info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight,
        "the icon is not RGBA"
    );
    let scale = f64::from(SIDE) / f64::from(info.width.max(info.height));
    let (width, height) = (
        f64::from(info.width) * scale,
        f64::from(info.height) * scale,
    );
    let (left, top) = (
        (f64::from(SIDE) - width) / 2.0,
        (f64::from(SIDE) - height) / 2.0,
    );
    let radius = f64::from(SIDE) * 0.2;
    let center = f64::from(SIDE) - radius - 1.0;
    let mut data = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            if let Some([r, g, b]) = dot
                && (px - center).hypot(py - center) <= radius
            {
                data.extend([255, r, g, b]);
                continue;
            }
            data.extend(average(
                &pixels,
                (info.width, info.height),
                [
                    (px - 0.5 - left) / scale,
                    (py - 0.5 - top) / scale,
                    (px + 0.5 - left) / scale,
                    (py + 0.5 - top) / scale,
                ],
            ));
        }
    }
    Ok(Icon {
        width: SIDE as i32,
        height: SIDE as i32,
        data,
    })
}

/// The average of the pixels in an area, as alpha, red, green, blue.
fn average(pixels: &[u8], (width, height): (u32, u32), area: [f64; 4]) -> [u8; 4] {
    let range = |from: f64, to: f64, most: u32| {
        let first = from.floor().clamp(0.0, f64::from(most)) as u32;
        let last = to.ceil().clamp(0.0, f64::from(most)) as u32;
        first..last
    };
    let mut sum = [0_u64; 4];
    let mut count = 0;
    for y in range(area[1], area[3], height) {
        for x in range(area[0], area[2], width) {
            let at = ((y * width + x) * 4) as usize;
            let alpha = u64::from(pixels[at + 3]);
            sum[0] += alpha;
            for channel in 0..3 {
                sum[channel + 1] += u64::from(pixels[at + channel]) * alpha;
            }
            count += 1;
        }
    }
    if count == 0 || sum[0] == 0 {
        return [0; 4];
    }
    let color = |channel: usize| (sum[channel] / sum[0]) as u8;
    [(sum[0] / count) as u8, color(1), color(2), color(3)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_a_square_with_a_dot_while_recording() {
        let icon = draw(None).unwrap();
        assert_eq!(icon.data.len(), (SIDE * SIDE * 4) as usize);
        assert!(icon.data.chunks(4).any(|pixel| pixel[0] > 200));
        let dotted = draw(Some(DOT)).unwrap();
        let corner = ((SIDE - 9) * SIDE + SIDE - 9) as usize * 4;
        assert_eq!(dotted.data[corner..corner + 4], [255, 0xd4, 0x45, 0x23]);
    }

    #[test]
    fn colors_are_averaged_by_how_solid_they_are() {
        let pixels = [100, 0, 0, 255, 200, 0, 0, 0];
        assert_eq!(
            average(&pixels, (2, 1), [0.0, 0.0, 2.0, 1.0]),
            [127, 100, 0, 0]
        );
        assert_eq!(average(&pixels, (2, 1), [5.0, 5.0, 6.0, 6.0]), [0; 4]);
    }
}
