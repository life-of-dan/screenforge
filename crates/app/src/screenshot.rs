//! Screenshots: a still, handed to the editor's window.

use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use screenforge_capture::still::Still;
use screenforge_capture::wayland::Target;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Emitter, Manager};

use crate::call::Call;
use crate::files::{png, unique};
use crate::pickers::{self, Drawn};
use crate::router::Context;
use crate::sources::{self, Source, hyprland};
use crate::toolbar::{self, TOOLBAR};
use crate::windows::{self, MAIN};
use crate::{notes, overlay};

/// What the compositor takes to show the screen without the toolbar or the pickers.
const SETTLE: Duration = Duration::from_millis(150);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    kind: String,
    source_id: String,
    area: Option<Drawn>,
}

pub fn capture(context: &Context, call: &Call) -> Result<Value> {
    let request: Request = call.get(0)?;
    let toolbar = context.app.get_webview_window(TOOLBAR);
    if let Some(toolbar) = &toolbar {
        overlay::hide(toolbar)?;
    }
    overlay::close(&context.app, notes::CAMERA);
    std::thread::sleep(SETTLE);
    let taken = take(context, &request);
    if let Err(error) = taken {
        toolbar::come_back(context)?;
        return Err(error);
    }
    Ok(json!("taken"))
}

fn take(context: &Context, request: &Request) -> Result<()> {
    let (still, source) = match (request.kind.as_str(), &request.area) {
        ("area", Some(drawn)) => {
            let monitors = hyprland()?.monitors()?;
            let (monitor, part) = drawn.on(&monitors)?;
            let source = sources::screen_source(monitor);
            let whole = sources::still(context, &source.target)?;
            let cut = whole.cut([part.x, part.y, part.width, part.height]);
            (cut, source)
        }
        ("area", None) => bail!("Area capture requested without an area"),
        _ => {
            let source = sources::find(&request.source_id)?;
            (sources::still(context, &source.target)?, source)
        }
    };
    hand_over(context, &request.kind, &still, &source)
}

/// A picture in a file of its own, for a page to read.
pub fn held(context: &Context, png: &[u8]) -> Result<std::path::PathBuf> {
    let folder = context.state.library.data_dir().join("captures");
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(format!("still-{}.png", unique()?));
    std::fs::write(&file, png)?;
    Ok(file)
}

/// Opens a still in the editor.
fn hand_over(context: &Context, kind: &str, still: &Still, source: &Source) -> Result<()> {
    let file = held(context, &still.png()?)?;
    toolbar::close(context);
    let is_window = matches!(source.target, Target::Window(_));
    context.app.emit_to(
        MAIN,
        "screenshot:captured",
        json!({
            "kind": kind,
            "file": file,
            "width": still.width,
            "height": still.height,
            "scaleFactor": source.scale,
            "windowTitle": source.title.as_deref().filter(|title| is_window && !title.is_empty()),
        }),
    )?;
    windows::raise(&context.app);
    Ok(())
}

/// The page has read a still's file.
pub fn read(context: &Context, call: &Call) -> Result<Value> {
    let file: std::path::PathBuf = call.get(0)?;
    let folder = context.state.library.data_dir().join("captures");
    if file.parent() == Some(folder.as_path()) {
        let _ = std::fs::remove_file(file);
    }
    Ok(Value::Null)
}

/// The shortcut's: draws an area, then takes it.
pub fn take_area(context: &Context) -> Result<()> {
    let main = context.app.get_webview_window(MAIN);
    let shown = main
        .as_ref()
        .is_some_and(|main| main.is_visible().unwrap_or(false));
    if let (Some(main), true) = (&main, shown) {
        main.hide()?;
    }
    let toolbar = context.app.get_webview_window(TOOLBAR);
    if let Some(toolbar) = &toolbar {
        overlay::hide(toolbar)?;
    }
    let restore = || {
        if toolbar.is_some() {
            let _ = toolbar::come_back(context);
        }
        if let (Some(main), true) = (&main, shown) {
            let _ = main.show();
        }
    };
    let area = pickers::select_area(context, true, None).inspect_err(|_| restore())?;
    if area.is_null() {
        restore();
        return Ok(());
    }
    std::thread::sleep(SETTLE);
    let request = Request {
        kind: "area".to_owned(),
        source_id: String::new(),
        area: Some(serde_json::from_value(area)?),
    };
    take(context, &request).inspect_err(|_| restore())
}

pub fn take_area_call(context: &Context, _call: &Call) -> Result<Value> {
    take_area(context)?;
    Ok(Value::Null)
}

/// Puts a picture on the clipboard, as it is.
pub fn copy(context: &Context, call: &Call) -> Result<Value> {
    let picture = png(call.bytes(0)?)?.to_vec();
    overlay::on_main(&context.app, move || -> Result<()> {
        let display = gtk::gdk::Display::default().context("there is no display")?;
        let clipboard = gtk::Clipboard::default(&display).context("there is no clipboard")?;
        let target = gtk::TargetEntry::new("image/png", gtk::TargetFlags::empty(), 0);
        let set = clipboard.set_with_data(&[target], move |_, selection, _| {
            selection.set(&gtk::gdk::Atom::intern("image/png"), 8, &picture);
        });
        anyhow::ensure!(set, "the clipboard was not taken");
        Ok(())
    })??;
    Ok(Value::Null)
}

/// Removes stills no page has read.
pub fn forget_old(data: &std::path::Path) {
    let _ = std::fs::remove_dir_all(data.join("captures"));
}
