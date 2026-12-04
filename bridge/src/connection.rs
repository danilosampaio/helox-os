//! One connection of the desktop: its requests, the answers, and what its terminals print.
//!
//! The desktop reaches the bridge in one of two ways. A page in an ordinary browser, as when the shell is
//! worked on, opens a WebSocket. On Redox the engine notices late what arrives on a socket it reads
//! itself, so there the desktop's window program stands in between: it opens two plain connections, each
//! used in one direction only (on Redox a read that waits holds back every write to the same socket), and
//! passes lines of JSON between them and the page.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, process, thread};

use serde::Deserialize;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::{auth, files, pty, system};

#[derive(Deserialize)]
struct Request {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

/// What the connection's thread, which alone writes to the desktop, is handed by the others.
pub enum Outgoing {
    /// Output of a terminal: four bytes with its number, then what it printed.
    Output(Vec<u8>),
    Exited(u32),
    /// A request that arrived as a line, on the connection kept for those.
    Asked(String),
    /// The connection the requests came on has ended.
    Gone,
}

/// Where the requests of the window program's second connection are sent: to the thread that serves its
/// first one. There is one desktop at a time, so the latest to arrive is the one.
pub type Lines = Arc<Mutex<Option<Sender<Outgoing>>>>;

/// The socket of a WebSocket connection whose first bytes were read to tell what it was: they are given
/// back before anything else is read.
pub struct Replayed {
    first: Vec<u8>,
    stream: TcpStream,
}

impl Read for Replayed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.first.is_empty() {
            return self.stream.read(buffer);
        }
        let count = self.first.len().min(buffer.len());
        buffer[..count].copy_from_slice(&self.first[..count]);
        self.first.drain(..count);
        Ok(count)
    }
}

impl Write for Replayed {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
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

/// The line to whoever started the session, who is root: what the desktop asks and the bridge, as the
/// person signed in, cannot do. A word a line goes out on `ask`; for the requests that have an answer
/// ("ok" or "no") it comes back, a line too, on `answers`.
pub struct Control {
    ask: File,
    answers: Option<BufReader<File>>,
}

impl Control {
    pub fn new(ask: File, answers: Option<File>) -> Control {
        Control { ask, answers: answers.map(BufReader::new) }
    }

    fn tell(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.ask, "{line}")?;
        self.ask.flush()
    }

    /// Asks and waits for the answer: whether it was "ok".
    fn ask(&mut self, line: &str) -> io::Result<bool> {
        let answers = self.answers.as_mut().ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "nobody answers: the bridge was started without --answers-fd"))?;
        writeln!(self.ask, "{line}")?;
        self.ask.flush()?;
        let mut answer = String::new();
        answers.read_line(&mut answer)?;
        Ok(answer.trim() == "ok")
    }
}

/// A text as the hexadecimal of its bytes: how a password travels on a line, whatever is in it. On the
/// line it has an "h" before it, so that an empty one is still a word.
fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(hex: &str) -> Option<String> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|at| hex.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok())).collect();
    String::from_utf8(bytes?).ok()
}

/// Where root leaves the list of disks and what the installer says, for the bridge to read.
const INSTALL_DISKS: &str = "/tmp/webdesk-install-disks.json";
const INSTALL_LOG: &str = "/tmp/webdesk-install.log";

/// The machine's settings a desktop may read and ask to change, and where each is kept.
const SETTINGS: [(&str, &str); 3] = [("keymap", "/etc/webdesk/keymap"), ("timezone", "/etc/webdesk/timezone"), ("language", "/etc/webdesk/language")];

/// What the bridge is there for.
pub enum Mode {
    /// The desktop of someone signed in: files, terminals, and requests about the session itself (sign out,
    /// shut down, restart), which the bridge cannot carry out and writes, one word a line, on `control`
    /// for whoever started the session.
    Session { control: Option<Mutex<Control>> },
    /// The sign-in screen. Nothing of the system is reachable: only the check of a name and a password, and
    /// shutting down or restarting.
    Greeter,
}

/// Takes a connection that has just arrived and serves it as what its first bytes say it is.
pub fn arrive(mut stream: TcpStream, token: &str, mode: &Mode, lines: &Lines) {
    let mut first = [0u8; 4];
    if stream.read_exact(&mut first).is_err() {
        return;
    }
    if &first == b"GET " {
        return serve(Replayed { first: first.to_vec(), stream }, token, mode);
    }
    // Otherwise it must say, in one line: webdesk-lines up|down TOKEN
    let mut hello = first.to_vec();
    let mut byte = [0u8; 1];
    while hello.last() != Some(&b'\n') && hello.len() < 200 {
        if stream.read_exact(&mut byte).is_err() {
            return;
        }
        hello.push(byte[0]);
    }
    let hello = String::from_utf8_lossy(&hello);
    let mut words = hello.split_whitespace();
    let (Some("webdesk-lines"), Some(direction), Some(given)) = (words.next(), words.next(), words.next()) else { return };
    if given != token {
        return;
    }
    match direction {
        "down" => answer_lines(stream, mode, lines),
        "up" => take_lines(stream, lines),
        _ => {}
    }
}

/// The window program's first connection: answers and what the terminals print go out on it, a line each.
/// The requests arrive from `take_lines`, which reads the other connection.
fn answer_lines(mut out: TcpStream, mode: &Mode, lines: &Lines) {
    let (to_desk, from_all) = mpsc::channel::<Outgoing>();
    if let Ok(mut current) = lines.lock() {
        *current = Some(to_desk.clone());
    }
    let mut terminals: HashMap<u32, OpenTerminal> = HashMap::new();
    let mut next_terminal = 1u32;
    let mut settled: Option<String> = None;

    for arrived in &from_all {
        let line = match arrived {
            Outgoing::Asked(body) => {
                let Ok(request) = serde_json::from_str::<Request>(&body) else {
                    eprintln!("webdesk-bridge: a line that is no request: {:.60}", body);
                    continue;
                };
                let outcome = match mode {
                    Mode::Greeter => greet(&request, &mut settled),
                    Mode::Session { control } => handle(&request, control.as_ref(), &mut terminals, &mut next_terminal, &to_desk),
                };
                match outcome {
                    Ok(result) => json!({ "id": request.id, "result": result }),
                    Err(error) => json!({ "id": request.id, "error": { "code": code_of(&error), "message": error.to_string() } }),
                }
            }
            Outgoing::Output(frame) => {
                let id = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]);
                json!({ "event": "pty.data", "pty": id, "data": base64(&frame[4..]) })
            }
            Outgoing::Exited(id) => {
                let code = terminals.remove(&id).and_then(|mut t| t.child.wait().ok()).and_then(|status| status.code());
                json!({ "event": "pty.exit", "pty": id, "code": code })
            }
            Outgoing::Gone => break,
        };
        // In one piece: written part by part it would travel as many small packets.
        if out.write_all(format!("{line}\n").as_bytes()).is_err() {
            break;
        }
        if let Some(word) = settled.take() {
            thread::sleep(Duration::from_millis(300));
            println!("{word}");
            process::exit(0);
        }
    }
    // The desktop went away: its terminals go with it.
    for (_, mut terminal) in terminals {
        pty::hang_up(&terminal.child);
        let _ = terminal.child.wait();
    }
}

/// The window program's second connection: each line is a request, handed to the thread that answers.
fn take_lines(stream: TcpStream, lines: &Lines) {
    // The first connection is made just before this one: its thread may be a moment from being ready.
    let mut to_desk = None;
    for _ in 0..40 {
        to_desk = lines.lock().ok().and_then(|current| current.clone());
        if to_desk.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let Some(to_desk) = to_desk else { return };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if to_desk.send(Outgoing::Asked(line)).is_err() {
            return;
        }
    }
    let _ = to_desk.send(Outgoing::Gone);
}

/// Bytes as base64 text, for what a terminal printed to travel inside a line of JSON.
pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let bits = u32::from(group[0]) << 16 | u32::from(*group.get(1).unwrap_or(&0)) << 8 | u32::from(*group.get(2).unwrap_or(&0));
        for (place, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            text.push(if place <= group.len() { LETTERS[(bits >> shift & 63) as usize] as char } else { '=' });
        }
    }
    text
}

fn serve(stream: Replayed, token: &str, mode: &Mode) {
    let peer = stream.stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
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
    if !never_wait(&socket.get_ref().stream) {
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
                // Those two are of the other way of connecting.
                Outgoing::Asked(_) | Outgoing::Gone => Ok(()),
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

fn send(socket: &mut WebSocket<Replayed>, value: Value) -> tungstenite::Result<()> {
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

fn root(control: Option<&Mutex<Control>>) -> io::Result<std::sync::MutexGuard<'_, Control>> {
    let control = control.ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "nobody to ask: the bridge was started without --control-fd"))?;
    control.lock().map_err(|_| io::Error::other("the control channel is broken"))
}

fn handle(
    request: &Request,
    control: Option<&Mutex<Control>>,
    terminals: &mut HashMap<u32, OpenTerminal>,
    next_terminal: &mut u32,
    to_socket: &Sender<Outgoing>,
) -> io::Result<Value> {
    let params = &request.params;
    match request.method.as_str() {
        "session.logout" | "session.shutdown" | "session.reboot" => {
            root(control)?.tell(&request.method["session.".len()..])?;
            Ok(Value::Null)
        }
        // Whether this is the password of whoever is signed in: what unlocks a locked screen.
        "session.check" => {
            let fine = root(control)?.ask(&format!("check h{}", hex(text(params, "password")?)))?;
            if !fine {
                // A wrong guess costs a moment, so that guessing by machine is slow.
                thread::sleep(Duration::from_secs(1));
            }
            Ok(json!(fine))
        }
        "session.password" => {
            let line = format!("password h{} h{}", hex(text(params, "old")?), hex(text(params, "new")?));
            if root(control)?.ask(&line)? {
                Ok(Value::Null)
            } else {
                thread::sleep(Duration::from_secs(1));
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "the current password is not that one"))
            }
        }
        "settings.get" => {
            let mut settings = serde_json::Map::new();
            for (name, path) in SETTINGS {
                settings.insert(name.into(), json!(std::fs::read_to_string(path).ok().map(|text| text.trim().to_string())));
            }
            // The layouts the system has, as its input program lists them.
            let listed = process::Command::new("inputd").arg("--keymaps").output().ok();
            let keymaps: Vec<String> = listed.map(|out| String::from_utf8_lossy(&out.stdout).split_whitespace().map(String::from).collect()).unwrap_or_default();
            settings.insert("keymaps".into(), json!(keymaps));
            Ok(Value::Object(settings))
        }
        "settings.set" => {
            let (name, value) = (text(params, "name")?, text(params, "value")?);
            // Only the settings there are, and a value that is one plain word: it travels on a line that
            // root reads.
            let known = SETTINGS.iter().any(|(setting, _)| *setting == name);
            let plain = !value.is_empty() && value.len() <= 64 && value.chars().all(|c| c.is_ascii_alphanumeric() || "_+-/".contains(c)) && !value.contains("..");
            if !known || !plain {
                return Err(bad("no such setting, or not a value for it"));
            }
            if root(control)?.ask(&format!("set {name} {value}"))? {
                Ok(Value::Null)
            } else {
                Err(bad("the value was refused"))
            }
        }
        "sys.info" => Ok(json!({
            "os": env::consts::OS,
            "arch": env::consts::ARCH,
            "home": env::var("HOME").ok(),
            "user": env::var("USER").ok(),
            "live": system::is_live(),
        })),
        // Installing to a disk is root's to do. It lists the disks into a file and answers; it starts the
        // installation and answers at once, and what the installer says as it goes is read from its log.
        "install.disks" => {
            if !root(control)?.ask("install list")? {
                return Err(io::Error::other("the disks could not be listed"));
            }
            let listed = std::fs::read_to_string(INSTALL_DISKS)?;
            serde_json::from_str(&listed).map_err(io::Error::other)
        }
        "install.start" => {
            let disk = text(params, "disk")?;
            // A disk as Redox names disks, and numbers: the line travels to root as it is.
            let plain = disk.len() <= 120 && disk.starts_with("/scheme/disk") && disk.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)) && !disk.contains("..");
            let place = match (params.get("first").and_then(Value::as_u64), params.get("sectors").and_then(Value::as_u64), params.get("partition").and_then(Value::as_u64)) {
                (Some(first), Some(sectors), None) => format!("free {first} {sectors}"),
                (None, None, Some(number)) => format!("partition {number}"),
                _ => return Err(bad("a free stretch (first, sectors) or a partition, one of them")),
            };
            if !plain {
                return Err(bad("not a disk"));
            }
            if root(control)?.ask(&format!("install start {disk} {place}"))? {
                Ok(Value::Null)
            } else {
                Err(bad("the installation was refused"))
            }
        }
        "install.status" => {
            let said = std::fs::read_to_string(INSTALL_LOG).unwrap_or_default();
            let lines: Vec<&str> = said.lines().collect();
            let last_with = |start: &str| lines.iter().rev().find_map(|line| line.strip_prefix(start)).map(str::trim);
            Ok(json!({
                "started": !lines.is_empty(),
                "step": last_with("step "),
                "percent": last_with("copy ").and_then(|n| n.parse::<u64>().ok()),
                "error": last_with("error: "),
                "done": lines.iter().any(|line| *line == "done"),
                "ended": last_with("exit ").is_some(),
            }))
        }
        // The wireless network: what the driver tells is read as it is; choosing a network is root's to do
        // (the passphrase is kept in a file of root's, and the driver takes orders from root only).
        "wifi.status" => system::wifi(),
        "wifi.scan" => {
            root(control)?.ask("wifi scan")?;
            Ok(Value::Null)
        }
        "wifi.connect" => {
            let (name, passphrase) = (text(params, "ssid")?, params.get("passphrase").and_then(Value::as_str).unwrap_or(""));
            // A network's name is 1 to 32 bytes; a WPA2 passphrase 8 to 63, and none for an open network.
            if name.is_empty() || name.len() > 32 || !(passphrase.is_empty() || (8..=63).contains(&passphrase.len())) {
                return Err(bad("a name of 1 to 32 bytes and a passphrase of 8 to 63"));
            }
            if root(control)?.ask(&format!("wifi connect h{} h{}", hex(name), hex(passphrase)))? {
                Ok(Value::Null)
            } else {
                Err(bad("the network was refused"))
            }
        }
        "wifi.forget" => {
            root(control)?.ask("wifi forget")?;
            Ok(Value::Null)
        }
        "sys.stats" => system::stats(params.get("processes").and_then(Value::as_bool).unwrap_or(true)),
        "net.status" => system::network(),
        "fs.list" => files::list(text(params, "path")?),
        "fs.bytes" => files::bytes(text(params, "path")?),
        "fs.read" => files::read(text(params, "path")?),
        "fs.write" => files::write(text(params, "path")?, text(params, "text")?),
        "fs.mkdir" => files::make_dir(text(params, "path")?),
        "fs.rename" => files::rename(text(params, "from")?, text(params, "to")?),
        "fs.copy" => files::copy(text(params, "from")?, text(params, "to")?),
        "fs.remove" => files::remove(text(params, "path")?, params.get("all").and_then(Value::as_bool).unwrap_or(false)),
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
