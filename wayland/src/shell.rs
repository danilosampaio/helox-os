//! The program's windows and menus: where they go in the Orbital window and how large they are.

use smithay::{
    delegate_xdg_shell,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, PopupKeyboardGrab, PopupKind, PopupPointerGrab,
        PopupUngrabStrategy, Window,
    },
    input::{pointer::Focus, Seat},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::{wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
    },
    utils::{Rectangle, Serial, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};

use crate::state::{Host, Mapped};

impl XdgShellHandler for Host {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.output.enter(surface.wl_surface());
        self.unplaced.push(Window::new_wayland_window(surface));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.unplaced.retain(|window| window.toplevel() != Some(&surface));
        let Some(at) = self.panes.iter().position(|pane| pane.holds(surface.wl_surface())) else {
            return;
        };
        let last = self.panes.iter().filter(|pane| !pane.windows.is_empty()).count() == 1;
        let pane = &mut self.panes[at];
        pane.windows.retain(|mapped| mapped.window.toplevel() != Some(&surface));
        pane.dirty = true;
        if pane.windows.is_empty() && !last {
            pane.gone = true;
            pane.focused = false;
        } else if pane.windows.is_empty() && !self.put_away {
            // The program's last window is gone, and the program itself is about to be (Firefox takes
            // a second to end): an empty window with its title bar is not left on the screen meanwhile.
            self.put_away = true;
            pane.window.set_flag(orbclient::WindowFlag::Hidden, true);
        }
        self.focus_front();
        self.retitle(at);
    }

    // A site installed as an app says that it is one only after its window was placed: it comes beside the others
    // then, not over the whole screen.
    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        if !Self::is_web_app(&surface) {
            return;
        }
        if let Some(at) = self.pane_of(surface.wl_surface()) {
            self.panes[at].window.set_flag(orbclient::WindowFlag::Maximized, false);
        }
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        if let Some(at) = self.pane_of(surface.wl_surface()) {
            self.retitle(at);
        }
    }

    // A main window fills the Orbital window whatever it asks for; it is still owed an answer, which
    // may be the first it gets (Firefox asks before it has drawn anything).
    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.place(&surface);
        self.configure(&surface);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.place(&surface);
        self.configure(&surface);
    }

    // Full screen (F11, a video) is the whole of the Orbital window, without the program's own bars.
    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<WlOutput>) {
        self.place(&surface);
        let Some(size) = self.pane_of(surface.wl_surface()).map(|at| self.panes[at].size) else {
            return;
        };
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Fullscreen);
            state.size = Some(size);
        });
        surface.send_configure();
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Fullscreen);
        });
        surface.send_configure();
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.keep_inside(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.keep_inside(&surface);
        surface.send_repositioned(token);
    }

    // A menu takes the keys and the mouse while it is open, so that a click outside it closes it.
    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        let Some(seat) = Seat::<Host>::from_resource(&seat) else {
            return;
        };
        let popup = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        if !self.panes.iter().any(|pane| pane.holds(&root)) {
            return;
        }
        let Ok(mut grab) = self.popups.grab_popup(root, popup, &seat, serial) else {
            return;
        };
        if let Some(keyboard) = seat.get_keyboard() {
            if keyboard.is_grabbed()
                && !(keyboard.has_grab(serial) || keyboard.has_grab(grab.previous_serial().unwrap_or(serial)))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(pointer) = seat.get_pointer() {
            if pointer.is_grabbed()
                && !(pointer.has_grab(serial)
                    || pointer.has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial())))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
    }
}

delegate_xdg_shell!(Host);

impl Host {
    /// Whether a window is one of the program's main windows, which fill the Orbital window. The others
    /// (a dialog: a window that names the one it belongs to) keep their own size, in the middle.
    fn fills(surface: &ToplevelSurface) -> bool {
        surface.parent().is_none()
    }

    /// Whether a window is of a site installed as an app: Firefox gives it a name of its own.
    fn is_web_app(toplevel: &ToplevelSurface) -> bool {
        let name = with_states(toplevel.wl_surface(), |states| {
            let data = states.data_map.get::<XdgToplevelSurfaceData>()?;
            data.lock().unwrap().app_id.clone()
        });
        if std::env::var_os("WEBDESK_WAYLAND_LOG").is_some() {
            eprintln!("webdesk-wayland: a window of {name:?}");
        }
        name.is_some_and(|name| name.contains(".webapp-"))
    }

    /// Where a window of the program goes, found when it first asks for something, by when it has named the one it
    /// belongs to: a dialog in that one's Orbital window, a main window in one of its own.
    fn place(&mut self, toplevel: &ToplevelSurface) {
        let Some(new) = self.unplaced.iter().position(|window| window.toplevel() == Some(toplevel)) else {
            return;
        };
        let belongs = toplevel.parent().and_then(|parent| self.pane_of(&parent));
        let empty = self.panes.iter().position(|pane| pane.windows.is_empty() && !pane.gone);
        let at = belongs.or(empty).or_else(|| {
            // A site installed as an app comes as a window beside the others; a browser's fills the screen.
            self.open_pane(!Self::is_web_app(toplevel)).map_err(|error| eprintln!("webdesk-wayland: one window fewer: {error}")).ok()
        });
        // With no window to be had from Orbital, it shares the newest one.
        let Some(at) = at.or(self.panes.len().checked_sub(1)) else {
            return;
        };
        let window = self.unplaced.remove(new);
        let pane = &mut self.panes[at];
        pane.windows.push(Mapped { window, at: (0, 0).into() });
        pane.closing = false;
        if self.put_away {
            self.put_away = false;
            pane.window.set_flag(orbclient::WindowFlag::Hidden, false);
        }
        self.focus_front();
        self.retitle(at);
    }

    /// After anything the program hands over for a surface: a window's first answer, and its place.
    pub fn committed(&mut self, surface: &WlSurface) {
        let new = self.unplaced.iter().filter_map(|window| window.toplevel()).find(|toplevel| toplevel.wl_surface() == surface);
        if let Some(toplevel) = new.cloned() {
            self.place(&toplevel);
        }
        let found = self.panes.iter().enumerate().find_map(|(at, pane)| {
            let index = pane.windows.iter().position(|mapped| mapped.window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == surface))?;
            Some((at, index))
        });
        if let Some((at, index)) = found {
            let size = self.panes[at].size;
            let toplevel = self.panes[at].windows[index].window.toplevel().unwrap().clone();
            if !toplevel.is_initial_configure_sent() {
                self.configure(&toplevel);
            }
            let mapped = &mut self.panes[at].windows[index];
            mapped.at = if Self::fills(&toplevel) {
                (0, 0).into()
            } else {
                let own = mapped.window.geometry().size;
                (((size.w - own.w) / 2).max(0), ((size.h - own.h) / 2).max(0)).into()
            };
        }

        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let _ = popup.send_configure();
            }
        }
    }

    /// Tells a window its size and state: a main window is as large as the Orbital window and is told
    /// it is maximized (which also takes its rounded corners and shadow away); a dialog picks its own.
    fn configure(&self, toplevel: &ToplevelSurface) {
        let fills = Self::fills(toplevel);
        let Some(pane) = self.pane_of(toplevel.wl_surface()).map(|at| &self.panes[at]) else {
            return;
        };
        let (size, focused) = (pane.size, pane.focused);
        toplevel.with_pending_state(|state| {
            if fills {
                state.states.set(xdg_toplevel::State::Maximized);
                state.size = Some(size);
            }
            if focused {
                state.states.set(xdg_toplevel::State::Activated);
            }
        });
        toplevel.send_configure();
    }

    /// An Orbital window changed size: the program's main window in it does with it. The screen the program
    /// sees is the whole screen, which may have changed too.
    pub fn resized(&mut self, at: usize, width: i32, height: i32) {
        let size = (width, height).into();
        if width <= 0 || height <= 0 || size == self.panes[at].size {
            return;
        }
        self.panes[at].size = size;
        if let Ok((screen_width, screen_height)) = orbclient::get_display_size() {
            let mode = smithay::output::Mode {
                size: (screen_width as i32, screen_height as i32).into(),
                refresh: 60_000,
            };
            self.output.change_current_state(Some(mode), None, None, None);
            self.output.set_preferred(mode);
        }
        for mapped in &self.panes[at].windows {
            let Some(toplevel) = mapped.window.toplevel() else {
                continue;
            };
            if Self::fills(toplevel) {
                toplevel.with_pending_state(|state| state.size = Some(size));
                toplevel.send_pending_configure();
            }
        }
        self.panes[at].dirty = true;
    }

    /// The window in front in the Orbital window that has the keys gets them; every window is told
    /// whether it is the one in use.
    pub fn focus_front(&mut self) {
        let front = self
            .panes
            .iter()
            .find(|pane| pane.focused)
            .and_then(|pane| pane.windows.last())
            .and_then(|mapped| mapped.window.toplevel())
            .map(|toplevel| toplevel.wl_surface().clone());
        for mapped in self.panes.iter().flat_map(|pane| &pane.windows) {
            let Some(toplevel) = mapped.window.toplevel() else {
                continue;
            };
            let active = Some(toplevel.wl_surface()) == front.as_ref();
            mapped.window.set_activated(active);
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        if keyboard.is_grabbed() {
            return;
        }
        keyboard.set_focus(self, front, SERIAL_COUNTER.next_serial());
    }

    /// An Orbital window is named after the program's main window in it.
    fn retitle(&mut self, at: usize) {
        let pane = &mut self.panes[at];
        let title = pane
            .windows
            .iter()
            .rev()
            .filter_map(|mapped| mapped.window.toplevel())
            .find(|toplevel| Self::fills(toplevel))
            .and_then(|toplevel| {
                with_states(toplevel.wl_surface(), |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|data| data.lock().unwrap().title.clone())
                })
            });
        if let Some(title) = title {
            // Orbital reads the title up to the first line break; a slash in it is fine.
            let title: String = title.chars().filter(|character| !character.is_control()).collect();
            if title != pane.window.title() {
                pane.window.set_title(&title);
            }
        }
    }

    /// A menu is placed where it fits in the Orbital window, which is all the screen there is.
    fn keep_inside(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        let Some(pane) = self.panes.iter().find(|pane| pane.holds(&root)) else {
            return;
        };
        let Some(mapped) = pane.windows.iter().find(|mapped| mapped.window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == &root)) else {
            return;
        };
        let mut target = Rectangle::from_size(pane.size);
        target.loc -= get_popup_toplevel_coords(&kind);
        target.loc -= mapped.at;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}
