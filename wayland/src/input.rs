//! What Orbital says of its window (keys, the mouse, its size, a click on its close button), handed on.

use orbclient::EventOption;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    desktop::WindowSurfaceType,
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::state::Host;
use crate::pure::key_number;

/// The numbers of the mouse buttons as programs for Linux know them: left, middle, right.
const BUTTONS: [u32; 3] = [0x110, 0x112, 0x111];

/// How far one notch of the wheel scrolls, in the units Wayland counts in.
const NOTCH: f64 = 15.0;


impl Host {
    /// Everything Orbital has to say of one of its windows since the last time.
    pub fn window_events(&mut self, id: u32) {
        // The windows keep their places for as long as this takes: they go between frames only.
        let Some(at) = self.panes.iter().position(|pane| pane.id == id) else {
            return;
        };
        let events: Vec<EventOption> = self.panes[at].window.events().map(|event| event.to_option()).collect();
        for event in events {
            if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() && !matches!(event, EventOption::Mouse(_)) {
                eprintln!("webdesk-wayland: {event:?}");
            }
            match event {
                EventOption::Key(key) => self.key(key.scancode, key.pressed),
                EventOption::Mouse(mouse) => {
                    self.pointer = (mouse.x as f64, mouse.y as f64).into();
                    self.moved(at);
                }
                EventOption::Hover(hover) if !hover.entered => self.left(),
                EventOption::Button(button) => self.pressed(at, [button.left, button.middle, button.right]),
                EventOption::Scroll(scroll) => self.scrolled(scroll.x, scroll.y),
                EventOption::Focus(focus) => {
                    self.panes[at].focused = focus.focused;
                    if focus.focused {
                        self.take_copied();
                    } else {
                        // Orbital tells the next window, not this one, when these keys are let go.
                        let held: Vec<u8> = self.keys.iter().copied().collect();
                        for scancode in held {
                            self.key(scancode, false);
                        }
                    }
                    self.focus_front();
                }
                EventOption::Resize(resize) => self.resized(at, resize.width as i32, resize.height as i32),
                EventOption::Quit(_) => self.close(at),
                _ => {}
            }
        }
    }

    fn key(&mut self, scancode: u8, pressed: bool) {
        // A key held down comes again and again from Orbital; the program repeats it by itself.
        let changed = if pressed {
            self.keys.insert(scancode)
        } else {
            self.keys.remove(&scancode)
        };
        if !changed {
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let state = if pressed { KeyState::Pressed } else { KeyState::Released };
        let time = self.time();
        keyboard.input::<(), _>(
            self,
            // The keyboard tables count from 8.
            (key_number(scancode) + 8).into(),
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| FilterResult::Forward,
        );
    }

    /// The surface under the pointer, and where that surface's corner is: the window in front first.
    fn under(&self, at: usize) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.panes[at].windows.iter().rev().find_map(|mapped| {
            let origin = mapped.at - mapped.window.geometry().loc;
            mapped
                .window
                .surface_under(self.pointer - origin.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, place)| (surface, (place + origin).to_f64()))
        })
    }

    fn moved(&mut self, at: usize) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let under = self.under(at);
        let event = MotionEvent {
            location: self.pointer,
            serial: SERIAL_COUNTER.next_serial(),
            time: self.time(),
        };
        pointer.motion(self, under, &event);
        pointer.frame(self);
    }

    /// The pointer went off the window: nothing of the program is under it any more.
    fn left(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = MotionEvent {
            location: self.pointer,
            serial: SERIAL_COUNTER.next_serial(),
            time: self.time(),
        };
        pointer.motion(self, None, &event);
        pointer.frame(self);
    }

    fn pressed(&mut self, at: usize, buttons: [bool; 3]) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        for (index, &down) in buttons.iter().enumerate() {
            if down == self.buttons[index] {
                continue;
            }
            self.buttons[index] = down;
            let serial = SERIAL_COUNTER.next_serial();
            if down && !pointer.is_grabbed() {
                self.click_to_type(at, serial);
            }
            let event = ButtonEvent {
                button: BUTTONS[index],
                state: if down { ButtonState::Pressed } else { ButtonState::Released },
                serial,
                time: self.time(),
            };
            pointer.button(self, &event);
            pointer.frame(self);
        }
    }

    /// A click in one of the program's windows gives that window the keys.
    fn click_to_type(&mut self, at: usize, serial: smithay::utils::Serial) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard.is_grabbed() {
            return;
        }
        let clicked = self.panes[at].windows.iter().rev().find_map(|mapped| {
            let origin = mapped.at - mapped.window.geometry().loc;
            mapped
                .window
                .surface_under(self.pointer - origin.to_f64(), WindowSurfaceType::ALL)
                .and_then(|_| mapped.window.toplevel())
                .map(|toplevel| toplevel.wl_surface().clone())
        });
        if let Some(surface) = clicked {
            keyboard.set_focus(self, Some(surface), serial);
        }
    }

    fn scrolled(&mut self, x: i32, y: i32) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        // Orbital counts notches, up and right as positive; Wayland counts down and right.
        let mut frame = AxisFrame::new(self.time()).source(AxisSource::Wheel);
        if x != 0 {
            frame = frame
                .value(Axis::Horizontal, x as f64 * NOTCH)
                .v120(Axis::Horizontal, x * 120);
        }
        if y != 0 {
            frame = frame
                .value(Axis::Vertical, -y as f64 * NOTCH)
                .v120(Axis::Vertical, -y * 120);
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    /// The close button of an Orbital window: the program's windows in it are asked to close, which lets
    /// the program ask about what is unsaved. A second click on the only one does not wait for it.
    fn close(&mut self, at: usize) {
        let only = self.panes.iter().filter(|pane| !pane.windows.is_empty()).count() <= 1;
        let pane = &mut self.panes[at];
        if only && (pane.closing || pane.windows.is_empty()) {
            self.stop.stop();
            return;
        }
        pane.closing = true;
        pane.gone |= pane.windows.is_empty();
        for mapped in &pane.windows {
            if let Some(toplevel) = mapped.window.toplevel() {
                toplevel.send_close();
            }
        }
    }
}
