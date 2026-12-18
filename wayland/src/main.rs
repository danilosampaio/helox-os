//! Runs one Wayland program in a window of Orbital.
//!
//! Redox's display server, Orbital, does not speak Wayland, and some programs ported to Redox (Firefox is
//! the one this was written for) draw through nothing else. This is the smallest Wayland server that
//! serves one such program: it starts the program, opens an Orbital window for each main window the program
//! has, copies what the program draws into them, and hands their keys and mouse on. A main window always
//! fills its Orbital window, whose title bar and buttons are Orbital's.
//!
//! usage: webdesk-wayland COMMAND [ARGUMENT]...
//!        webdesk-wayland --web-app ID FIREFOX     a site installed as an app in Firefox, in a window of its own
//!
//! There is one of these for a person at a time. Started again, it asks the one there for the window, and ends.

mod asks;
mod card;
mod clipboard;
mod draw;
mod input;
mod pure;
mod shell;
mod state;

use std::{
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

use asks::Asks;
use state::{ClientState, Host};

/// How often what the program drew is put on the screen, and the program told it may draw again.
const FRAME: Duration = Duration::from_millis(16);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args_os().skip(1).peekable();
    let app = match arguments.next_if(|first| first == "--web-app").and_then(|_| arguments.next()) {
        Some(id) => Some(asks::web_app(&id.to_string_lossy())?),
        None => None,
    };
    let Some(command) = arguments.next() else {
        eprintln!("usage: webdesk-wayland [--web-app ID] COMMAND [ARGUMENT]...");
        exit(2);
    };
    let Some(asks) = Asks::alone_or_ask(app.as_ref())? else {
        return Ok(());
    };

    let mut event_loop: EventLoop<Host> = EventLoop::try_new()?;
    let display: Display<Host> = Display::new()?;
    let handle = event_loop.handle();
    let ears = asks.ears()?;
    let mut host = Host::new(&display, event_loop.get_signal(), handle.clone(), asks, app.is_none())?;
    handle.insert_source(Generic::new(ears, Interest::READ, Mode::Level), |_, ears, host| {
        if let Ok((ear, _)) = ears.accept() {
            host.asks.heard_by(ear);
        }
        Ok(PostAction::Continue)
    })?;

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

    handle.insert_source(Timer::from_duration(FRAME), |_, _, host| {
        host.frame();
        TimeoutAction::ToDuration(FRAME)
    })?;

    let mut program = Command::new(&command);
    if host.card.is_some() {
        program.env("HELOX_RENDER_CARD", card::PATH);
    }
    host.program = Some(
        program
            .args(arguments)
            .args(app.iter().flat_map(|app| app.arguments()))
            .env("WAYLAND_DISPLAY", &socket_name)
            .env("HELOX_ASKS", host.asks.address())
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
