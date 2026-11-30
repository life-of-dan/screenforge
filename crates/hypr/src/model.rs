use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x < self.x + self.width
            && point.y < self.y + self.height
    }

    /// The part both cover, if any.
    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > 0.0 && height > 0.0).then_some(Rect {
            x,
            y,
            width,
            height,
        })
    }
}

/// A workspace as windows and monitors name it. Hyprland 0.57 gives special ones an address and
/// a type but no number; before that, a negative number was all they had.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Workspace {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub address: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

impl Workspace {
    /// Whether it lies over the normal one, like a scratchpad.
    pub fn is_special(&self) -> bool {
        self.kind == "special" || self.id.is_some_and(|id| id < 0)
    }

    fn is_none(&self) -> bool {
        self.address.is_empty() && matches!(self.id, None | Some(0))
    }

    fn is(&self, other: &Workspace) -> bool {
        if self.is_none() || other.is_none() {
            return false;
        }
        if self.address.is_empty() || other.address.is_empty() {
            self.id == other.id
        } else {
            self.address == other.address
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub model: String,
    /// The position is logical, the size is in pixels before scale and rotation.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub refresh_rate: f64,
    pub scale: f64,
    #[serde(default)]
    pub transform: u8,
    #[serde(default)]
    pub focused: bool,
    pub active_workspace: Workspace,
    #[serde(default)]
    pub special_workspace: Workspace,
}

impl Monitor {
    /// What to call it.
    pub fn label(&self) -> String {
        if self.model.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.model, self.name)
        }
    }

    /// Where it sits on the desktop, in logical coordinates.
    pub fn area(&self) -> Rect {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        // Odd transforms turn the monitor a quarter, so its sides swap.
        let (width, height) = if self.transform % 2 == 1 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        Rect {
            x: self.x,
            y: self.y,
            width: width / scale,
            height: height / scale,
        }
    }

    /// Whether a workspace is on screen here: the active one, or a special one over it.
    pub fn shows(&self, workspace: &Workspace) -> bool {
        workspace.is(&self.active_workspace) || workspace.is(&self.special_workspace)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub address: String,
    pub class: String,
    pub title: String,
    pub at: [f64; 2],
    pub size: [f64; 2],
    pub workspace: Workspace,
    pub monitor: i64,
    #[serde(default)]
    pub pid: i64,
    pub mapped: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub floating: bool,
    #[serde(default)]
    pub pinned: bool,
    /// 0 is none; a fullscreen window covers the tiled ones.
    #[serde(default)]
    pub fullscreen: i64,
    /// 0 is the focused window; the higher, the longer ago.
    #[serde(default, rename = "focusHistoryID")]
    pub focus_history: i64,
    /// What `ext_foreign_toplevel_list` calls the window.
    #[serde(default)]
    pub stable_id: String,
}

impl Window {
    pub fn area(&self) -> Rect {
        Rect {
            x: self.at[0],
            y: self.at[1],
            width: self.size[0],
            height: self.size[1],
        }
    }
}

/// A keyboard's layout, in xkb's words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Keyboard {
    pub rules: String,
    pub model: String,
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub main: bool,
}
