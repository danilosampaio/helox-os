//! What the server keeps: the Orbital window, the program's windows in it, and the Wayland protocols served.

use std::{collections::HashSet, process::Child, time::Instant};

use orbclient::Renderer;
use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_compositor, delegate_data_device, delegate_kde_decoration, delegate_output, delegate_seat,
    delegate_shm,
    desktop::{PopupManager, Window},
    input::{
        dnd::{DnDGrab, DndGrabHandler, GrabType, Source},
        keyboard::XkbConfig,
        pointer::{CursorImageStatus, Focus},
        Seat, SeatHandler, SeatState,
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::LoopSignal,
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as Decorations,
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
            Client, Display, DisplayHandle, Resource,
        },
    },
    utils::{Logical, Point, Serial, Size, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, CompositorClientState, CompositorHandler, CompositorState,
        },
        output::{OutputHandler, OutputManagerState},
        selection::{
            data_device::{
                set_data_device_focus, DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler,
            },
            SelectionHandler,
        },
        shell::{
            kde::decoration::{KdeDecorationHandler, KdeDecorationState},
            xdg::XdgShellState,
        },
        shm::{ShmHandler, ShmState},
    },
};

/// One window of the program, and where its frame's top left corner is in the Orbital window.
pub struct Mapped {
    pub window: Window,
    pub at: Point<i32, Logical>,
}

pub struct Host {
    pub start: Instant,
    pub display: DisplayHandle,
    pub stop: LoopSignal,

    /// The Orbital window: the program's whole screen.
    pub window: orbclient::Window,
    pub size: Size<i32, Logical>,
    pub output: Output,
    /// Whether the Orbital window is the one the person is typing into.
    pub focused: bool,

    /// The program's windows, the one in front last.
    pub windows: Vec<Mapped>,
    pub popups: PopupManager,
    /// Something was drawn since the last frame.
    pub dirty: bool,

    pub seat: Seat<Host>,
    /// Keys held down, by Orbital's numbers, and the mouse buttons likewise.
    pub keys: HashSet<u8>,
    pub buttons: [bool; 3],
    pub pointer: Point<f64, Logical>,

    /// The program, once started, and how many frames ago it was last asked whether it still runs.
    pub program: Option<Child>,
    pub asked: u32,
    /// The person asked to close the window once already.
    pub closing: bool,
    /// The Orbital window was taken off the screen because the program has no window left.
    pub put_away: bool,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub seat_state: SeatState<Host>,
    pub data_device_state: DataDeviceState,
    pub decoration_state: KdeDecorationState,
    pub _output_state: OutputManagerState,
}

impl Host {
    pub fn new(display: &Display<Host>, stop: LoopSignal) -> Result<Host, Box<dyn std::error::Error>> {
        let handle = display.handle();

        // The window opens at a fair part of the screen and is then made as large as Orbital lets a
        // window be, which is how a browser is wanted; Orbital says the size it settled on in an event.
        let (screen_width, screen_height) = orbclient::get_display_size()?;
        let mut window = orbclient::Window::new_flags(
            -1,
            -1,
            (screen_width * 3 / 4).max(320),
            (screen_height * 3 / 4).max(240),
            "",
            &[orbclient::WindowFlag::Async, orbclient::WindowFlag::Resizable],
        )
        .ok_or("no window from Orbital")?;
        window.set_flag(orbclient::WindowFlag::Maximized, true);
        let size = Size::from((window.width() as i32, window.height() as i32));

        let output = Output::new(
            "orbital".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Helox".into(),
                model: "Orbital window".into(),
                serial_number: "".into(),
            },
        );
        let _global = output.create_global::<Host>(&handle);
        // The program is told the size of the whole screen, not of the window it draws in: a browser
        // hands that size to web pages, and a screen of 1920x1047 is one no monitor has (YouTube holds
        // it against the browser; see the README).
        let mode = Mode {
            size: (screen_width as i32, screen_height as i32).into(),
            refresh: 60_000,
        };
        output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            Some(Scale::Integer(1)),
            Some((0, 0).into()),
        );
        output.set_preferred(mode);

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&handle, "orbital");
        // With every field empty the layout is the one XKB_DEFAULT_LAYOUT names (the desktop sets it).
        seat.add_keyboard(XkbConfig::default(), 400, 30)?;
        seat.add_pointer();

        Ok(Host {
            start: Instant::now(),
            stop,
            window,
            size,
            output,
            focused: true,
            windows: Vec::new(),
            popups: PopupManager::default(),
            dirty: true,
            seat,
            keys: HashSet::new(),
            buttons: [false; 3],
            pointer: (0.0, 0.0).into(),
            program: None,
            asked: 0,
            closing: false,
            put_away: false,
            compositor_state: CompositorState::new::<Host>(&handle),
            xdg_shell_state: XdgShellState::new::<Host>(&handle),
            shm_state: ShmState::new::<Host>(&handle, vec![]),
            seat_state,
            data_device_state: DataDeviceState::new::<Host>(&handle),
            // Orbital draws the title bar: the program is told to draw none.
            decoration_state: KdeDecorationState::new::<Host>(&handle, Decorations::Server),
            _output_state: OutputManagerState::new_with_xdg_output::<Host>(&handle),
            display: handle,
        })
    }

    pub fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// The window of the program a surface is the main surface of.
    pub fn mapped(&self, surface: &WlSurface) -> Option<&Mapped> {
        self.windows
            .iter()
            .find(|mapped| mapped.window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == surface))
    }

    /// Once a frame: put on the screen what was drawn, let the program draw again, and see that it lives.
    pub fn frame(&mut self) {
        if self.dirty {
            self.dirty = false;
            self.draw();
        }
        let elapsed = self.start.elapsed();
        for mapped in &self.windows {
            let output = &self.output;
            mapped
                .window
                .send_frame(output, elapsed, Some(std::time::Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
        }
        self.popups.cleanup();
        let _ = self.display.flush_clients();

        self.asked += 1;
        if self.asked >= 30 {
            self.asked = 0;
            if let Some(program) = &mut self.program {
                if matches!(program.try_wait(), Ok(Some(_)) | Err(_)) {
                    self.stop.stop();
                }
            }
        }
    }
}

/// What is kept for each program that connects.
#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

impl CompositorHandler for Host {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(mapped) = self.mapped(&root) {
                mapped.window.on_commit();
            }
        }
        self.committed(surface);
        self.dirty = true;
    }
}

impl BufferHandler for Host {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for Host {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for Host {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Host> {
        &mut self.seat_state
    }

    // Orbital has one pointer for every window and no way to ask for another.
    fn cursor_image(&mut self, _seat: &Seat<Self>, _image: CursorImageStatus) {}

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|surface| self.display.get_client(surface.id()).ok());
        set_data_device_focus(&self.display, seat, client);
    }
}

// Copying and pasting, and dragging, inside the program. Nothing goes to or comes from the other
// programs: Orbital has a clipboard, but neither the COSMIC apps nor GTK use it on Redox, and reading it
// while it holds something never ends.
impl SelectionHandler for Host {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Host {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

impl DndGrabHandler for Host {}

impl WaylandDndGrabHandler for Host {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        _icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        kind: GrabType,
    ) {
        let pointer = seat.get_pointer().unwrap();
        match (kind, pointer.grab_start_data()) {
            (GrabType::Pointer, Some(start)) => {
                let grab = DnDGrab::new_pointer(&self.display, start, source, seat);
                pointer.set_grab(self, grab, serial, Focus::Keep);
            }
            _ => source.cancel(),
        }
    }
}

impl OutputHandler for Host {}

impl KdeDecorationHandler for Host {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.decoration_state
    }
}

delegate_compositor!(Host);
delegate_shm!(Host);
delegate_seat!(Host);
delegate_data_device!(Host);
delegate_output!(Host);
delegate_kde_decoration!(Host);
