//! One connection of the desktop: its requests, the answers, and what its terminals print.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, process, thread};

use serde::Deserialize;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::{auth, files, pty};

#[derive(Deserialize)]
struct Request {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

/// What a terminal's reader thread hands to the connection, which alone writes to the socket.
enum Outgoing {
    /// Output of a terminal: four bytes with its number, then what it printed.
    Output(Vec<u8>),
    Exited(u32),
}

struct OpenTerminal {
    master: File,
    child: std::process::Child,
}

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}

fn text<'a>(params: &'a Value, name: &str) -> io::Result<&'a str> {
    params.get(name).and_then(Value::as_str).ok_or_else(|| bad(&format!("missing the text parameter \"{name}\"")))
}

fn number(params: &Value, name: &str) -> io::Result<u64> {
    params.get(name).and_then(Value::as_u64).ok_or_else(|| bad(&format!("missing the number parameter \"{name}\"")))
}

/// How long the connection waits for its terminals before it looks at the socket again.
const TURN: Duration = Duration::from_millis(10);
/// How often the desktop is sent an empty message. The engine on Redox notices what has arrived on a
/// socket late, or not until something else happens on it. Measured there with thirty questions asked one
/// after another: without this beat one answer in three took two seconds or more to be seen, with it none
/// took more than a sixteenth of a second. It is not a cure: an app's first questions can still take two
/// seconds. A message shorter than a terminal's number is one of these, and the desktop drops it.
const BEAT: Duration = Duration::from_millis(20);

/// What the bridge is there for.
pub enum Mode {
    /// The desktop of someone signed in: files, terminals, and requests about the session itself (sign out,
    /// shut down, restart), which the bridge cannot carry out and writes, one word a line, on `control`
    /// for whoever started the session.
    Session { control: Option<Mutex<File>> },
    /// The sign-in screen. Nothing of the system is reachable: only the check of a name and a password, and
    /// shutting down or restarting.
    Greeter,
}

pub fn serve(stream: TcpStream, token: &str, mode: &Mode) {
    let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
    let mut socket = match tungstenite::accept(stream) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("webdesk-bridge: {peer}: not a WebSocket: {error}");
            return;
        }
    };
    // From here on the socket never makes this thread wait: on Redox a read that waits holds back every
    // write to the same socket, even from another thread, and a read cannot be told to give up after a
    // while. So the thread takes what has arrived, waits a moment for its terminals instead, and repeats.
    if !never_wait(socket.get_ref()) {
        return;
    }

    let (to_socket, from_terminals) = mpsc::channel::<Outgoing>();
    let mut terminals: HashMap<u32, OpenTerminal> = HashMap::new();
    let mut next_terminal = 1u32;
    let mut authorized = false;
    // What the sign-in screen settled, once it has: the bridge says it and ends.
    let mut settled: Option<String> = None;
    let mut last_beat = Instant::now();

    'connection: loop {
        // Every whole message that has arrived.
        loop {
            match socket.read() {
                Ok(Message::Text(body)) => {
                    let request: Request = match serde_json::from_str(body.as_str()) {
                        Ok(request) => request,
                        Err(_) => break 'connection,
                    };
                    let outcome = if !authorized {
                        // Nothing is answered before the token: not even what the methods are.
                        if request.method == "auth" && request.params.get("token").and_then(Value::as_str) == Some(token) {
                            authorized = true;
                            Ok(Value::Null)
                        } else {
                            let _ = send(&mut socket, json!({ "id": request.id, "error": { "code": "unauthorized", "message": "wrong token" } }));
                            break 'connection;
                        }
                    } else {
                        match mode {
                            Mode::Greeter => greet(&request, &mut settled),
                            Mode::Session { control } => handle(&request, control.as_ref(), &mut terminals, &mut next_terminal, &to_socket),
                        }
                    };
                    let reply = match outcome {
                        Ok(result) => json!({ "id": request.id, "result": result }),
                        Err(error) => json!({ "id": request.id, "error": { "code": code_of(&error), "message": error.to_string() } }),
                    };
                    if !went(send(&mut socket, reply)) {
                        break 'connection;
                    }
                    if let Some(word) = settled.take() {
                        // The answer is given a moment to leave before the bridge does.
                        let _ = socket.flush();
                        thread::sleep(Duration::from_millis(300));
                        println!("{word}");
                        process::exit(0);
                    }
                }
                Ok(Message::Close(_)) => break 'connection,
                Ok(_) => {}
                Err(tungstenite::Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => break 'connection,
            }
        }
        // What the terminals printed meanwhile, or print within a moment.
        if authorized && last_beat.elapsed() >= BEAT {
            last_beat = Instant::now();
            if !went(socket.send(Message::binary(Vec::new()))) {
                break;
            }
        }
        let mut next = match from_terminals.recv_timeout(TURN) {
            Ok(outgoing) => Some(outgoing),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        while let Some(outgoing) = next {
            let sent = match outgoing {
                Outgoing::Output(frame) => socket.send(Message::binary(frame)),
                Outgoing::Exited(id) => {
                    let code = terminals.remove(&id).and_then(|mut t| t.child.wait().ok()).and_then(|status| status.code());
                    socket.send(Message::text(json!({ "event": "pty.exit", "pty": id, "code": code }).to_string()))
                }
            };
            if !went(sent) {
                break 'connection;
            }
            next = from_terminals.try_recv().ok();
        }
        // What the socket could not take at once goes out as it makes room.
        if !went(socket.flush()) {
            break;
        }
    }
    // The desktop went away: its terminals go with it.
    for (_, mut terminal) in terminals {
        pty::hang_up(&terminal.child);
        let _ = terminal.child.wait();
    }
}

/// Makes reads and writes on the socket return at once when they would have to wait.
fn never_wait(stream: &TcpStream) -> bool {
    let fd = stream.as_raw_fd();
    // SAFETY: the descriptor is the open socket of `stream`, and these calls only read and set its flags.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    }
}

/// Whether the connection is still there after sending: a message the socket had no room for stays queued.
fn went(sent: tungstenite::Result<()>) -> bool {
    match sent {
        Ok(()) => true,
        Err(tungstenite::Error::Io(error)) => error.kind() == io::ErrorKind::WouldBlock,
        Err(_) => false,
    }
}

fn send(socket: &mut WebSocket<TcpStream>, value: Value) -> tungstenite::Result<()> {
    socket.send(Message::text(value.to_string()))
}

fn code_of(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "not_found",
        io::ErrorKind::PermissionDenied => "denied",
        io::ErrorKind::AlreadyExists => "exists",
        io::ErrorKind::DirectoryNotEmpty => "not_empty",
        io::ErrorKind::InvalidInput => "invalid",
        io::ErrorKind::Unsupported => "unsupported",
        _ => "failed",
    }
}

/// The sign-in screen's requests. One that settles what happens next leaves it in `outcome`.
fn greet(request: &Request, outcome: &mut Option<String>) -> io::Result<Value> {
    let params = &request.params;
    match request.method.as_str() {
        "greeter.login" => {
            let user = text(params, "user")?;
            if !auth::may_sign_in(user, text(params, "password")?) {
                // A wrong guess costs a moment, so that guessing by machine is slow.
                thread::sleep(Duration::from_secs(1));
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "wrong name or password"));
            }
            *outcome = Some(format!("login {user}"));
            Ok(Value::Null)
        }
        "greeter.shutdown" | "greeter.reboot" => {
            *outcome = Some(request.method["greeter.".len()..].to_string());
            Ok(Value::Null)
        }
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "unknown method")),
    }
}

fn handle(
    request: &Request,
    control: Option<&Mutex<File>>,
    terminals: &mut HashMap<u32, OpenTerminal>,
    next_terminal: &mut u32,
    to_socket: &Sender<Outgoing>,
) -> io::Result<Value> {
    let params = &request.params;
    match request.method.as_str() {
        "session.logout" | "session.shutdown" | "session.reboot" => {
            let control = control.ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "nobody to ask: the bridge was started without --control-fd"))?;
            let word = &request.method["session.".len()..];
            let mut control = control.lock().map_err(|_| io::Error::other("the control channel is broken"))?;
            writeln!(control, "{word}")?;
            control.flush()?;
            Ok(Value::Null)
        }
        "sys.info" => Ok(json!({
            "os": env::consts::OS,
            "arch": env::consts::ARCH,
            "home": env::var("HOME").ok(),
            "user": env::var("USER").ok(),
        })),
        "fs.list" => files::list(text(params, "path")?),
        "fs.read" => files::read(text(params, "path")?),
        "fs.write" => files::write(text(params, "path")?, text(params, "text")?),
        "fs.mkdir" => files::make_dir(text(params, "path")?),
        "fs.rename" => files::rename(text(params, "from")?, text(params, "to")?),
        "fs.remove" => files::remove(text(params, "path")?),
        "pty.open" => {
            let cols = number(params, "cols")?.clamp(2, 500) as u16;
            let rows = number(params, "rows")?.clamp(2, 300) as u16;
            let terminal = pty::open(cols, rows)?;
            let id = *next_terminal;
            *next_terminal += 1;
            let mut reader = terminal.master.try_clone()?;
            let to_socket = to_socket.clone();
            thread::spawn(move || {
                let mut buffer = [0u8; 16 * 1024];
                loop {
                    match reader.read(&mut buffer) {
                        // The far side closed: the shell ended.
                        Ok(0) | Err(_) => break,
                        Ok(count) => {
                            let mut frame = Vec::with_capacity(4 + count);
                            frame.extend_from_slice(&id.to_be_bytes());
                            frame.extend_from_slice(&buffer[..count]);
                            if to_socket.send(Outgoing::Output(frame)).is_err() {
                                return;
                            }
                        }
                    }
                }
                let _ = to_socket.send(Outgoing::Exited(id));
            });
            terminals.insert(id, OpenTerminal { master: terminal.master, child: terminal.child });
            Ok(json!({ "pty": id }))
        }
        "pty.write" => {
            let terminal = terminal_of(terminals, params)?;
            terminal.master.write_all(text(params, "data")?.as_bytes())?;
            Ok(Value::Null)
        }
        "pty.resize" => {
            let cols = number(params, "cols")?.clamp(2, 500) as u16;
            let rows = number(params, "rows")?.clamp(2, 300) as u16;
            pty::resize(&terminal_of(terminals, params)?.master, cols, rows)?;
            Ok(Value::Null)
        }
        "pty.close" => {
            pty::hang_up(&terminal_of(terminals, params)?.child);
            Ok(Value::Null)
        }
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "unknown method")),
    }
}

fn terminal_of<'a>(terminals: &'a mut HashMap<u32, OpenTerminal>, params: &Value) -> io::Result<&'a mut OpenTerminal> {
    let id = number(params, "pty")? as u32;
    terminals.get_mut(&id).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such terminal"))
}
