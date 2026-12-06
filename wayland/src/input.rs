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

/// The numbers of the mouse buttons as programs for Linux know them: left, middle, right.
const BUTTONS: [u32; 3] = [0x110, 0x112, 0x111];

/// How far one notch of the wheel scrolls, in the units Wayland counts in.
const NOTCH: f64 = 15.0;

/// A key's number as programs for Linux know it, from the number Orbital gives it. The two agree on
/// the main block of the keyboard; Orbital has numbers of its own for the keypad and gives the arrows
/// and their neighbours the numbers the keypad has on Linux.
fn key_number(scancode: u8) -> u32 {
    match scancode {
        orbclient::K_HOME => 102,
        orbclient::K_UP => 103,
        orbclient::K_PGUP => 104,
        orbclient::K_LEFT => 105,
        orbclient::K_RIGHT => 106,
        orbclient::K_END => 107,
        orbclient::K_DOWN => 108,
        orbclient::K_PGDN => 109,
        orbclient::K_INS => 110,
        orbclient::K_DEL => 111,
        orbclient::K_NUM_0 => 82,
        orbclient::K_NUM_1 => 79,
        orbclient::K_NUM_2 => 80,
        orbclient::K_NUM_3 => 81,
        orbclient::K_NUM_4 => 75,
        orbclient::K_NUM_5 => 76,
        orbclient::K_NUM_6 => 77,
        orbclient::K_NUM_7 => 71,
        orbclient::K_NUM_8 => 72,
        orbclient::K_NUM_9 => 73,
        orbclient::K_NUM_PERIOD => 83,
        orbclient::K_NUM_PLUS => 78,
        orbclient::K_NUM_MINUS => 74,
        orbclient::K_NUM_ASTERISK => 55,
        orbclient::K_NUM_SLASH => 98,
        orbclient::K_NUM_ENTER => 96,
        orbclient::K_PRTSC => 99,
        orbclient::K_LEFT_SUPER => 125,
        orbclient::K_RIGHT_SUPER => 126,
        orbclient::K_APP => 127,
        orbclient::K_VOLUME_TOGGLE => 113,
        orbclient::K_VOLUME_DOWN => 114,
        orbclient::K_VOLUME_UP => 115,
        same => same as u32,
    }
}

impl Host {
    /// Everything Orbital has to say since the last time.
    pub fn window_events(&mut self) {
        let events: Vec<EventOption> = self.window.events().map(|event| event.to_option()).collect();
        for event in events {
            if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() && !matches!(event, EventOption::Mouse(_)) {
                eprintln!("webdesk-wayland: {event:?}");
            }
            match event {
                EventOption::Key(key) => self.key(key.scancode, key.pressed),
                EventOption::Mouse(mouse) => {
                    self.pointer = (mouse.x as f64, mouse.y as f64).into();
                    self.moved();
                }
                EventOption::Hover(hover) if !hover.entered => self.left(),
                EventOption::Button(button) => self.pressed([button.left, button.middle, button.right]),
                EventOption::Scroll(scroll) => self.scrolled(scroll.x, scroll.y),
                EventOption::Focus(focus) => {
                    self.focused = focus.focused;
                    if !focus.focused {
                        // Orbital tells the next window, not this one, when these keys are let go.
                        let held: Vec<u8> = self.keys.iter().copied().collect();
                        for scancode in held {
                            self.key(scancode, false);
                        }
                    }
                    self.focus_front();
                }
                EventOption::Resize(resize) => self.resized(resize.width as i32, resize.height as i32),
                EventOption::Quit(_) => self.close(),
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
    fn under(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.windows.iter().rev().find_map(|mapped| {
            let origin = mapped.at - mapped.window.geometry().loc;
            mapped
                .window
                .surface_under(self.pointer - origin.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, place)| (surface, (place + origin).to_f64()))
        })
    }

    fn moved(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let under = self.under();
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

    fn pressed(&mut self, buttons: [bool; 3]) {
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
                self.click_to_type(serial);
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
    fn click_to_type(&mut self, serial: smithay::utils::Serial) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard.is_grabbed() {
            return;
        }
        let clicked = self.windows.iter().rev().find_map(|mapped| {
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

    /// The close button of the Orbital window: the program's windows are asked to close, which lets
    /// the program ask about what is unsaved. A second click does not wait for it.
    fn close(&mut self) {
        if self.closing || self.windows.is_empty() {
            self.stop.stop();
            return;
        }
        self.closing = true;
        for mapped in &self.windows {
            if let Some(toplevel) = mapped.window.toplevel() {
                toplevel.send_close();
            }
        }
    }
}
