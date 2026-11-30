//! Moves and clicks a virtual pointer, for tests in the sandbox. Refuses to run anywhere else.
//!
//!   pointer move 100 200 click drag 10 10 300 200 wait 500 ...

use anyhow::{Context, Result, bail};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_pointer::ButtonState, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ignore ZwlrVirtualPointerV1);

const SIZE: (u32, u32) = (1280, 720);
const LEFT: u32 = 0x110;

struct Pointer {
    pointer: ZwlrVirtualPointerV1,
    queue: EventQueue<State>,
    time: u32,
}

impl Pointer {
    fn send(&mut self, act: impl FnOnce(&ZwlrVirtualPointerV1, u32)) -> Result<()> {
        self.time += 10;
        act(&self.pointer, self.time);
        self.pointer.frame();
        self.queue.roundtrip(&mut State)?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        Ok(())
    }

    fn move_to(&mut self, x: u32, y: u32) -> Result<()> {
        self.send(|pointer, time| pointer.motion_absolute(time, x, y, SIZE.0, SIZE.1))
    }

    fn press(&mut self, state: ButtonState) -> Result<()> {
        self.send(|pointer, time| pointer.button(time, LEFT, state))
    }
}

fn main() -> Result<()> {
    if std::env::var("HOME").as_deref() != Ok("/home/sandbox") {
        bail!("this is for the sandbox alone");
    }
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<State>(&connection)?;
    let handle = queue.handle();
    let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &handle, ());
    let mut pointer = Pointer {
        pointer,
        queue,
        time: 1,
    };
    let mut words = std::env::args().skip(1);
    let number = |words: &mut dyn Iterator<Item = String>| -> Result<u32> {
        Ok(words.next().context("a number is missing")?.parse()?)
    };
    while let Some(word) = words.next() {
        match word.as_str() {
            "move" => {
                let (x, y) = (number(&mut words)?, number(&mut words)?);
                pointer.move_to(x, y)?;
            }
            "click" => {
                pointer.press(ButtonState::Pressed)?;
                pointer.press(ButtonState::Released)?;
            }
            "drag" => {
                let [x, y, to_x, to_y] = [
                    number(&mut words)?,
                    number(&mut words)?,
                    number(&mut words)?,
                    number(&mut words)?,
                ];
                // A window hears of a press only once it knows the pointer is in it.
                pointer.move_to(x.saturating_sub(3), y)?;
                std::thread::sleep(std::time::Duration::from_millis(200));
                pointer.move_to(x, y)?;
                pointer.press(ButtonState::Pressed)?;
                for step in 1..=10 {
                    let along = |from: u32, to: u32| {
                        (f64::from(from)
                            + (f64::from(to) - f64::from(from)) * f64::from(step) / 10.0)
                            as u32
                    };
                    pointer.move_to(along(x, to_x), along(y, to_y))?;
                }
                pointer.press(ButtonState::Released)?;
            }
            "wait" => {
                std::thread::sleep(std::time::Duration::from_millis(number(&mut words)?.into()))
            }
            other => bail!("{other} is not something to do"),
        }
    }
    Ok(())
}
