//! Runs one Wayland program in a window of Orbital.
//!
//! Redox's display server, Orbital, does not speak Wayland, and some programs ported to Redox (Firefox is
//! the one this was written for) draw through nothing else. This is the smallest Wayland server that
//! serves one such program: it opens an Orbital window, starts the program with that window as its whole
//! screen, copies what the program draws into the window, and hands the window's keys and mouse on. The
//! program's main window always fills the Orbital window, whose title bar and buttons are Orbital's.
//!
//! usage: webdesk-wayland COMMAND [ARGUMENT]...

mod clipboard;
mod draw;
mod input;
mod pure;
mod shell;
mod state;

use std::{
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    process::{exit, Command},
    sync::Arc,
    time::Duration,
};

use smithay::{
    reexports::{
        calloop::{
            generic::Generic,
            timer::{TimeoutAction, Timer},
            EventLoop, Interest, Mode, PostAction,
        },
        wayland_server::Display,
    },
    wayland::socket::ListeningSocketSource,
};

use state::{ClientState, Host};

/// How often what the program drew is put on the screen, and the program told it may draw again.
const FRAME: Duration = Duration::from_millis(16);

/// The Orbital window's file, for the event loop to wait on. The window itself stays with the `Host`.
struct WindowFile(RawFd);

impl AsFd for WindowFile {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // The window lives as long as the event loop that holds this.
        unsafe { BorrowedFd::borrow_raw(self.0) }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let Some(command) = arguments.next() else {
        eprintln!("usage: webdesk-wayland COMMAND [ARGUMENT]...");
        exit(2);
    };

    let mut event_loop: EventLoop<Host> = EventLoop::try_new()?;
    let display: Display<Host> = Display::new()?;
    let mut host = Host::new(&display, event_loop.get_signal())?;
    let handle = event_loop.handle();

    // Where the program finds us: a socket in XDG_RUNTIME_DIR under the first free name.
    let socket = ListeningSocketSource::new_auto()?;
    let socket_name = socket.socket_name().to_os_string();
    handle.insert_source(socket, |stream, _, host| {
        let _ = host
            .display
            .insert_client(stream, Arc::new(ClientState::default()));
    })?;
    handle.insert_source(
        Generic::new(display, Interest::READ, Mode::Level),
        |_, display, host| {
            // Safety: the display is not dropped.
            unsafe { display.get_mut().dispatch_clients(host)? };
            Ok(PostAction::Continue)
        },
    )?;

    // Keys, the mouse and what the person does to the window.
    handle.insert_source(
        Generic::new(
            WindowFile(host.window.as_raw_fd()),
            Interest::READ,
            Mode::Level,
        ),
        |_, _, host| {
            host.window_events();
            Ok(PostAction::Continue)
        },
    )?;

    handle.insert_source(Timer::from_duration(FRAME), |_, _, host| {
        host.frame();
        TimeoutAction::ToDuration(FRAME)
    })?;

    host.program = Some(
        Command::new(&command)
            .args(arguments)
            .env("WAYLAND_DISPLAY", &socket_name)
            .spawn()
            .map_err(|error| format!("{}: {error}", command.to_string_lossy()))?,
    );

    host.take_copied();

    event_loop.run(None, &mut host, |_| {})?;

    // The window was closed with the program still there, or the program ended.
    let status = host.program.take().and_then(|mut program| {
        let _ = program.kill();
        program.wait().ok()
    });
    exit(status.and_then(|status| status.code()).unwrap_or(0));
}
