//! What the server keeps: the Orbital windows, the program's windows in them, and the Wayland protocols served.

use std::{
    collections::HashSet,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    process::Child,
    time::Instant,
};

use orbclient::Renderer;
use smithay::{
    backend::renderer::utils::{on_commit_buffer_handler, CommitCounter},
    backend::allocator::dmabuf::Dmabuf,
    delegate_compositor, delegate_data_device, delegate_dmabuf, delegate_kde_decoration, delegate_output,
    delegate_seat, delegate_shm,
    desktop::{find_popup_root_surface, PopupManager, Window},
    input::{
        dnd::{DnDGrab, DndGrabHandler, GrabType, Source},
        keyboard::XkbConfig,
        pointer::{CursorImageStatus, Focus},
        Seat, SeatHandler, SeatState,
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{self, generic::Generic, Interest, LoopHandle, LoopSignal, PostAction, RegistrationToken},
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as Decorations,
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
            backend::ObjectId, Client, Display, DisplayHandle, Resource,
        },
    },
    utils::{Logical, Point, Serial, Size, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, CompositorClientState, CompositorHandler, CompositorState,
        },
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        output::{OutputHandler, OutputManagerState},
        selection::data_device::{
            set_data_device_focus, DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler,
        },
        shell::{
            kde::decoration::{KdeDecorationHandler, KdeDecorationState},
            xdg::XdgShellState,
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::{asks::Asks, card::Card, clipboard::Clipboard};

/// An Orbital window's file, for the event loop to wait on. The window itself stays with its `Pane`.
struct WindowFile(RawFd);

impl AsFd for WindowFile {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // Taken out of the event loop before its window is closed (`Host::frame`).
        unsafe { BorrowedFd::borrow_raw(self.0) }
    }
}

/// One window of the program, and where its frame's top left corner is in the Orbital window.
pub struct Mapped {
    pub window: Window,
    pub at: Point<i32, Logical>,
}

/// A window of Orbital: there is one for each main window of the program, with the dialogs that belong to it.
pub struct Pane {
    pub id: u32,
    pub window: orbclient::Window,
    pub size: Size<i32, Logical>,
    /// Whether it is the window the person is typing into.
    pub focused: bool,
    /// The program's windows in it, the one in front last.
    pub windows: Vec<Mapped>,
    /// Something was drawn since the last frame.
    pub dirty: bool,
    /// What Orbital was last given to show (see draw.rs): the card's picture by its number, where in it the
    /// window starts, the commit of the surface it was at, and that surface.
    pub by_card: Option<(u32, i32, i32, CommitCounter, ObjectId)>,
    /// The card's pictures Orbital was given and keeps, by their numbers; None once it refused one.
    pub given: Option<Vec<u32>>,
    /// The person asked to close it once already.
    pub closing: bool,
    /// Its program's window is gone: it goes with the next frame.
    pub gone: bool,
    /// What the event loop knows it by.
    token: Option<RegistrationToken>,
}

impl Pane {
    /// Opened at a fair part of the screen and then, for a browser, made as large as Orbital lets a window be;
    /// Orbital says the size it settled on in an event.
    fn open(id: u32, large: bool) -> Result<Pane, Box<dyn std::error::Error>> {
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
        if large {
            window.set_flag(orbclient::WindowFlag::Maximized, true);
        }
        Ok(Pane {
            id,
            size: Size::from((window.width() as i32, window.height() as i32)),
            window,
            focused: true,
            windows: Vec::new(),
            dirty: true,
            by_card: None,
            given: Some(Vec::new()),
            closing: false,
            gone: false,
            token: None,
        })
    }

    pub fn holds(&self, surface: &WlSurface) -> bool {
        self.windows
            .iter()
            .any(|mapped| mapped.window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == surface))
    }
}

pub struct Host {
    pub start: Instant,
    pub display: DisplayHandle,
    pub stop: LoopSignal,
    pub events: LoopHandle<'static, Host>,

    /// The Orbital windows, and the number the next one gets.
    pub panes: Vec<Pane>,
    next: u32,
    /// The program's windows that have no place yet: which they go in is known when they first ask for a size.
    pub unplaced: Vec<Window>,
    pub output: Output,
    pub popups: PopupManager,

    pub seat: Seat<Host>,
    /// Keys held down, by Orbital's numbers, and the mouse buttons likewise.
    pub keys: HashSet<u8>,
    pub buttons: [bool; 3],
    pub pointer: Point<f64, Logical>,

    /// The program, once started, and how many frames ago it was last asked whether it still runs.
    pub program: Option<Child>,
    pub asked: u32,
    /// The last Orbital window was taken off the screen because the program has no window left.
    pub put_away: bool,
    /// What others ask of the program while it runs.
    pub asks: Asks,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    /// The graphics card, when there is one that draws, and what programs hand over of it.
    pub card: Option<Card>,
    pub dmabuf_state: DmabufState,
    pub seat_state: SeatState<Host>,
    pub data_device_state: DataDeviceState,
    pub clipboard: Clipboard,
    pub decoration_state: KdeDecorationState,
    pub _output_state: OutputManagerState,
}

impl Host {
    /// `large`: whether the first window is as large as the screen, as a browser is wanted.
    pub fn new(
        display: &Display<Host>,
        stop: LoopSignal,
        events: LoopHandle<'static, Host>,
        asks: Asks,
        large: bool,
    ) -> Result<Host, Box<dyn std::error::Error>> {
        let handle = display.handle();
        let (screen_width, screen_height) = orbclient::get_display_size()?;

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

        let mut host = Host {
            start: Instant::now(),
            stop,
            events,
            panes: Vec::new(),
            next: 0,
            unplaced: Vec::new(),
            output,
            popups: PopupManager::default(),
            seat,
            keys: HashSet::new(),
            buttons: [false; 3],
            pointer: (0.0, 0.0).into(),
            program: None,
            asked: 0,
            put_away: false,
            asks,
            compositor_state: CompositorState::new::<Host>(&handle),
            xdg_shell_state: XdgShellState::new::<Host>(&handle),
            shm_state: ShmState::new::<Host>(&handle, vec![]),
            card: None,
            dmabuf_state: DmabufState::new(),
            seat_state,
            data_device_state: DataDeviceState::new::<Host>(&handle),
            clipboard: Clipboard::default(),
            // Orbital draws the title bar: the program is told to draw none.
            decoration_state: KdeDecorationState::new::<Host>(&handle, Decorations::Server),
            _output_state: OutputManagerState::new_with_xdg_output::<Host>(&handle),
            display: handle,
        };
        host.card = Card::open();
        if host.card.is_some() {
            host.dmabuf_state.create_global::<Host>(&host.display, Card::formats());
        }
        // Up before the program has anything to show, so that the person sees that it is starting.
        host.open_pane(large)?;
        Ok(host)
    }

    /// One more window of Orbital, which has the keyboard from now on. Gives its place among `panes`.
    pub fn open_pane(&mut self, large: bool) -> Result<usize, Box<dyn std::error::Error>> {
        let id = self.next;
        self.next += 1;
        let mut pane = Pane::open(id, large)?;
        // Keys, the mouse and what the person does to the window.
        pane.token = Some(self.events.insert_source(
            Generic::new(WindowFile(pane.window.as_raw_fd()), Interest::READ, calloop::Mode::Level),
            move |_, _, host| {
                host.window_events(id);
                Ok(PostAction::Continue)
            },
        )?);
        for other in &mut self.panes {
            other.focused = false;
        }
        self.panes.push(pane);
        Ok(self.panes.len() - 1)
    }

    /// The Orbital window a surface shows in: a window's, one attached to it, or a menu's.
    pub fn pane_of(&self, surface: &WlSurface) -> Option<usize> {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(popup) = self.popups.find_popup(&root) {
            root = find_popup_root_surface(&popup).ok()?;
        }
        self.panes.iter().position(|pane| pane.holds(&root))
    }

    pub fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// Once a frame: put on the screen what was drawn, let the program draw again, and see that it lives.
    pub fn frame(&mut self) {
        for pane in self.panes.iter_mut().filter(|pane| pane.gone) {
            if let Some(token) = pane.token.take() {
                self.events.remove(token);
            }
        }
        self.panes.retain(|pane| !pane.gone);
        let elapsed = self.start.elapsed();
        for pane in &mut self.panes {
            if pane.dirty {
                pane.dirty = false;
                pane.draw(self.card.as_mut());
            }
            for mapped in &pane.windows {
                let output = &self.output;
                mapped
                    .window
                    .send_frame(output, elapsed, Some(std::time::Duration::ZERO), |_, _| {
                        Some(output.clone())
                    });
            }
        }
        self.popups.cleanup();
        self.give_copied();
        let _ = self.display.flush_clients();

        self.asked += 1;
        if self.asked >= 30 {
            self.asked = 0;
            self.asks.pass_on();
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
            let window = self
                .panes
                .iter()
                .flat_map(|pane| pane.windows.iter().map(|mapped| &mapped.window))
                .find(|window| window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == &root));
            if let Some(window) = window {
                window.on_commit();
            }
        }
        self.committed(surface);
        match self.pane_of(surface) {
            Some(at) => self.panes[at].dirty = true,
            // A menu on its way out is tied to no window any more: where it was is drawn again.
            None => self.panes.iter_mut().for_each(|pane| pane.dirty = true),
        }
    }
}

impl BufferHandler for Host {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        if let Some(number) = self.card.as_mut().and_then(|card| card.forget(buffer)) {
            for pane in &mut self.panes {
                pane.forget(number);
            }
        }
    }
}

impl ShmHandler for Host {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl DmabufHandler for Host {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    /// Taken as it comes: what the card cannot give is found when the picture is fetched.
    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, _dmabuf: Dmabuf, notifier: ImportNotifier) {
        let _ = notifier.successful::<Host>();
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
delegate_dmabuf!(Host);
delegate_seat!(Host);
delegate_data_device!(Host);
delegate_output!(Host);
delegate_kde_decoration!(Host);
