//! The service bridge of the web desktop.
//!
//! The desktop is a web page and can do nothing to the system by itself. This program runs beside it and
//! answers its requests (list a folder, read a file, open a terminal) over a WebSocket on the loopback
//! address. Whoever connects must first present the token the session was started with.
//!
//! Started with `--greeter` it serves the sign-in screen instead, as root: it checks a name and a password,
//! or takes an order to shut down or restart, prints the outcome on its standard output and ends.
//!
//! With `--verify NAME` or `--set-password NAME` it serves nobody: it is what the session's root script
//! runs to check or change a password that a desktop sent it. The passwords come on the standard input,
//! one a line, each written as an "h" and the hexadecimal of its bytes; the exit status is the answer.

mod auth;
mod connection;
mod files;
mod pty;
mod system;

use std::fs::File;
use std::io::BufRead;
use std::net::TcpListener;
use std::os::fd::FromRawFd;
use std::sync::{Arc, Mutex};
use std::{env, fs, process, thread};

use connection::{Control, Lines, Mode};

fn main() {
    let mut listen = String::from("127.0.0.1:7878");
    let mut token = None;
    let mut greeter = false;
    let mut control = None;
    let mut answers = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => listen = args.next().unwrap_or_else(|| usage()),
            "--token" => token = Some(args.next().unwrap_or_else(|| usage())),
            "--token-file" => {
                let path = args.next().unwrap_or_else(|| usage());
                match fs::read_to_string(&path) {
                    Ok(text) => token = Some(text.trim().to_string()),
                    Err(error) => {
                        eprintln!("webdesk-bridge: cannot read the token file {path}: {error}");
                        process::exit(1);
                    }
                }
            }
            "--greeter" => greeter = true,
            "--control-fd" => {
                let Ok(fd) = args.next().unwrap_or_else(|| usage()).parse::<i32>() else { usage() };
                // SAFETY: whoever started the bridge left this descriptor open for it, and nothing else here uses it.
                control = Some(unsafe { File::from_raw_fd(fd) });
            }
            "--answers-fd" => {
                let Ok(fd) = args.next().unwrap_or_else(|| usage()).parse::<i32>() else { usage() };
                // SAFETY: as above.
                answers = Some(unsafe { File::from_raw_fd(fd) });
            }
            "--verify" | "--set-password" => {
                let name = args.next().unwrap_or_else(|| usage());
                let mut given = std::io::stdin().lock().lines().map_while(Result::ok).map(|line| line.trim().strip_prefix('h').and_then(connection::from_hex));
                let Some(Some(password)) = given.next() else { process::exit(2) };
                let mut fine = auth::may_sign_in(&name, &password);
                if arg == "--set-password" {
                    let Some(Some(new)) = given.next() else { process::exit(2) };
                    fine = fine && auth::set_password(&name, &new);
                }
                process::exit(if fine { 0 } else { 1 });
            }
            _ => usage(),
        }
    }
    let control = control.map(|ask| Mutex::new(Control::new(ask, answers)));
    let mode = Arc::new(if greeter { Mode::Greeter } else { Mode::Session { control } });
    let lines: Lines = Arc::new(Mutex::new(None));
    let token = match token {
        Some(token) if !token.is_empty() => token,
        _ => usage(),
    };

    // The address may still be held for a moment by a bridge that has just been ended, at a sign-out.
    let mut tries = 0;
    let listener = loop {
        match TcpListener::bind(&listen) {
            Ok(listener) => break listener,
            Err(error) if tries < 20 && error.kind() == std::io::ErrorKind::AddrInUse => {
                tries += 1;
                thread::sleep(std::time::Duration::from_millis(500));
            }
            Err(error) => {
                eprintln!("webdesk-bridge: cannot listen on {listen}: {error}");
                process::exit(1);
            }
        }
    };
    eprintln!("webdesk-bridge: listening on {listen}");
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let (token, mode, lines) = (token.clone(), Arc::clone(&mode), Arc::clone(&lines));
                thread::spawn(move || connection::arrive(stream, &token, &mode, &lines));
            }
            Err(error) => eprintln!("webdesk-bridge: a connection failed to arrive: {error}"),
        }
    }
}

fn usage() -> ! {
    eprintln!("usage: webdesk-bridge (--token TOKEN | --token-file PATH) [--listen ADDRESS:PORT] [--control-fd NUMBER [--answers-fd NUMBER] | --greeter]\n       webdesk-bridge (--verify | --set-password) NAME");
    process::exit(2);
}
