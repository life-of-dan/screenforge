//! Lists what could be recorded right now. Only reads Hyprland's IPC socket.

use screenforge_hypr::{Hyprland, Target, targets};

fn main() -> anyhow::Result<()> {
    let hyprland = Hyprland::current().ok_or_else(|| anyhow::anyhow!("not on Hyprland"))?;
    let (monitors, windows) = (hyprland.monitors()?, hyprland.windows()?);
    for target in targets(&monitors, &windows, std::process::id().into()) {
        match target {
            Target::Monitor {
                name,
                area,
                refresh_rate,
                ..
            } => {
                println!(
                    "monitor {name} {}x{} at {refresh_rate:.0} Hz",
                    area.width, area.height
                )
            }
            Target::Window {
                app, area, monitor, ..
            } => {
                println!("window  {app} {}x{} on {monitor}", area.width, area.height)
            }
        }
    }
    println!("pointer {:?}", hyprland.pointer()?);
    Ok(())
}
