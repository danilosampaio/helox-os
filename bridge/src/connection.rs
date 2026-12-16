//! One connection of the desktop: its requests and the answers.
//!
//! The desktop reaches the bridge in one of two ways. A page in an ordinary browser, as when the shell is
//! worked on, opens a WebSocket. On Redox the engine notices late what arrives on a socket it reads
//! itself, so there the desktop's window program stands in between: it opens two plain connections, each
//! used in one direction only (on Redox a read that waits holds back every write to the same socket), and
//! passes lines of JSON between them and the page.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, process, thread};

use serde::Deserialize;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::{auth, system};

#[derive(Deserialize)]
struct Request {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

/// What the thread that answers the window program, which alone writes to it, is handed by the thread that
/// reads its requests.
pub enum Outgoing {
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

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}

fn text<'a>(params: &'a Value, name: &str) -> io::Result<&'a str> {
    params.get(name).and_then(Value::as_str).ok_or_else(|| bad(&format!("missing the text parameter \"{name}\"")))
}

/// How long the connection waits before it looks at the socket again.
const TURN: Duration = Duration::from_millis(10);
/// How often the desktop is sent an empty message. The engine on Redox notices what has arrived on a
/// socket late, or not until something else happens on it. Measured there with thirty questions asked one
/// after another: without this beat one answer in three took two seconds or more to be seen, with it none
/// took more than a sixteenth of a second. It is not a cure: an app's first questions can still take two
/// seconds. It is the only message that is not text, and the desktop drops it.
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
const INSTALL_LOOK: &str = "/tmp/webdesk-install-look.json";
const UPDATE_CHECK: &str = "/tmp/webdesk-update.json";
const UPDATE_LOG: &str = "/tmp/webdesk-update.log";

/// The machine's settings a desktop may read and ask to change, and where each is kept.
const SETTINGS: [(&str, &str); 3] = [("keymap", "/etc/webdesk/keymap"), ("timezone", "/etc/webdesk/timezone"), ("language", "/etc/webdesk/language")];

/// What the bridge is there for.
pub enum Mode {
    /// The desktop of someone signed in: the system, and requests about the session itself (sign out,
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

/// The window program's first connection: answers go out on it, a line each. The requests arrive from
/// `take_lines`, which reads the other connection.
fn answer_lines(mut out: TcpStream, mode: &Mode, lines: &Lines) {
    let (to_desk, from_all) = mpsc::channel::<Outgoing>();
    if let Ok(mut current) = lines.lock() {
        *current = Some(to_desk);
    }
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
                    Mode::Session { control } => handle(&request, control.as_ref()),
                };
                match outcome {
                    Ok(result) => json!({ "id": request.id, "result": result }),
                    Err(error) => json!({ "id": request.id, "error": { "code": code_of(&error), "message": error.to_string() } }),
                }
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
    // while. So the thread takes what has arrived, waits a moment, and repeats.
    if !never_wait(&socket.get_ref().stream) {
        return;
    }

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
                            Mode::Session { control } => handle(&request, control.as_ref()),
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
        if authorized && last_beat.elapsed() >= BEAT {
            last_beat = Instant::now();
            if !went(socket.send(Message::binary(Vec::new()))) {
                break;
            }
        }
        thread::sleep(TURN);
        // What the socket could not take at once goes out as it makes room.
        if !went(socket.flush()) {
            break;
        }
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

/// A disk as Redox names disks, and a number: the line travels to root as it is.
fn disk_named(params: &Value) -> io::Result<&str> {
    let disk = text(params, "disk")?;
    let plain = disk.len() <= 120 && disk.starts_with("/scheme/disk") && disk.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)) && !disk.contains("..");
    if plain { Ok(disk) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "not a disk")) }
}

fn number(params: &Value, name: &str) -> io::Result<u64> {
    params.get(name).and_then(Value::as_u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("{name}: a number")))
}

fn handle(request: &Request, control: Option<&Mutex<Control>>) -> io::Result<Value> {
    let params = &request.params;
    match request.method.as_str() {
        "session.logout" | "session.shutdown" | "session.reboot" => {
            root(control)?.tell(&request.method["session.".len()..])?;
            Ok(Value::Null)
        }
        // An app that is a program of its own (the file manager, the terminal, the text editor): the
        // session's script starts it, and knows which names there are.
        "app.start" => {
            let name = text(params, "name")?;
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_lowercase()) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "no such app"));
            }
            if root(control)?.ask(&format!("start {name}"))? {
                Ok(Value::Null)
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "no such app"))
            }
        }
        // The apps that packages installed (see system::installed_apps), and the start of one, by the
        // name of its entry: the session's script reads the entry itself for the program to start.
        "apps.installed" => Ok(system::installed_apps()),
        "app.open" => {
            let entry = text(params, "entry")?;
            if entry.is_empty() || !entry.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "no such app"));
            }
            if root(control)?.ask(&format!("open {entry}"))? {
                Ok(Value::Null)
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "no such app"))
            }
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
            let disk = disk_named(params)?;
            let place = match (params.get("first").and_then(Value::as_u64), params.get("sectors").and_then(Value::as_u64), params.get("partition").and_then(Value::as_u64)) {
                (Some(first), Some(sectors), None) => format!("free {first} {sectors}"),
                (None, None, Some(number)) => format!("partition {number}"),
                _ => return Err(bad("a free stretch (first, sectors) or a partition, one of them")),
            };
            if root(control)?.ask(&format!("install start {disk} {place}"))? {
                Ok(Value::Null)
            } else {
                Err(bad("the installation was refused"))
            }
        }
        // How small another system's partition can be made, and making it so, or taking one out: root's too,
        // and told of as an installation is.
        "install.look" => {
            let (disk, number) = (disk_named(params)?, number(params, "partition")?);
            if !root(control)?.ask(&format!("install look {disk} {number}"))? {
                return Err(io::Error::other("the partition could not be looked at"));
            }
            serde_json::from_str(&std::fs::read_to_string(INSTALL_LOOK)?).map_err(io::Error::other)
        }
        "install.resize" | "install.delete" | "install.repair" => {
            let (disk, number_) = (disk_named(params)?, number(params, "partition")?);
            let deed = match request.method.as_str() {
                "install.resize" => format!("resize {number_} {}", number(params, "sectors")?),
                "install.repair" => format!("repair {number_}"),
                _ => format!("delete {number_}"),
            };
            if root(control)?.ask(&format!("install start {disk} {deed}"))? {
                Ok(Value::Null)
            } else {
                Err(bad("the change was refused"))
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
                // What it is called there: "Helox", or "Helox 2" beside another one.
                "name": last_with("name "),
                // The entry made in the firmware's list of what to start, or why there is none.
                "entry": last_with("entry "),
                "noEntry": last_with("no-entry "),
                // Whether the next start, that one only, goes to it.
                "next": lines.iter().any(|line| *line == "next"),
                "done": lines.iter().any(|line| *line == "done"),
                "ended": last_with("exit ").is_some(),
            }))
        }
        // Updating Helox (helox-update) is root's too: whether there is a newer release, read from a file root
        // writes; the update, started and then told of as an installation is, line by line.
        "update.check" => {
            if !root(control)?.ask("update check")? {
                return Err(io::Error::other("Helox's package server could not be asked"));
            }
            serde_json::from_str(&std::fs::read_to_string(UPDATE_CHECK)?).map_err(io::Error::other)
        }
        "update.start" => {
            if root(control)?.ask("update start")? {
                Ok(Value::Null)
            } else {
                Err(bad("the update was refused (one is already under way?)"))
            }
        }
        "update.status" => {
            let said = std::fs::read_to_string(UPDATE_LOG).unwrap_or_default();
            let lines: Vec<&str> = said.lines().collect();
            Ok(json!({
                "started": !lines.is_empty(),
                "lines": lines.iter().rev().take(12).rev().collect::<Vec<_>>(),
                "ended": lines.iter().rev().find_map(|line| line.strip_prefix("exit ")).map(|code| code.trim() == "0"),
                // The release has a newer boot loader, which an update does not put on the disk.
                "loader": lines.iter().any(|line| line.starts_with("loader: ")),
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
        "sound.status" => system::sound(),
        "sound.volume" => match params.get("volume").and_then(Value::as_u64) {
            Some(volume) if volume <= 100 => system::set_volume(volume as u8),
            _ => Err(bad("a volume from 0 to 100")),
        },
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "unknown method")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(method: &str, params: Value) -> io::Result<Value> {
        handle(&Request { id: 1, method: method.into(), params }, None)
    }

    /// Refused for what was asked, before anyone is asked: what a page cannot get through.
    fn refused(method: &str, params: Value) {
        let error = ask(method, params.clone()).expect_err(&format!("{method} {params} was let through"));
        assert_ne!(error.kind(), io::ErrorKind::Unsupported, "{method} {params} went as far as asking root");
    }

    /// Let through to root (here there is no root to ask, which is the error that comes back).
    fn let_through(method: &str, params: Value) {
        let error = ask(method, params.clone()).expect_err("no root to ask here");
        assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{method} {params}: {error}");
    }

    #[test]
    fn texts_travel_as_hexadecimal_and_back() {
        for text in ["", "HeloxNet", "senha com espaço e ç", "a;b\nc'd\"e"] {
            assert_eq!(from_hex(&hex(text)).as_deref(), Some(text));
        }
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
        assert_eq!(from_hex("ff"), None, "not UTF-8");
    }

    #[test]
    fn only_plain_app_names_reach_root() {
        let_through("app.start", json!({ "name": "files" }));
        refused("app.start", json!({ "name": "" }));
        refused("app.start", json!({ "name": "files; reboot" }));
        refused("app.start", json!({ "name": "../bin/sh" }));
        refused("app.start", json!({}));
        let_through("app.open", json!({ "entry": "neverball" }));
        let_through("app.open", json!({ "entry": "org.example_App-1" }));
        refused("app.open", json!({ "entry": "../../etc/passwd" }));
        refused("app.open", json!({ "entry": "a b" }));
        refused("app.open", json!({ "entry": "" }));
    }

    #[test]
    fn only_known_settings_with_plain_values_reach_root() {
        let_through("settings.set", json!({ "name": "timezone", "value": "America/Fortaleza" }));
        let_through("settings.set", json!({ "name": "keymap", "value": "br" }));
        refused("settings.set", json!({ "name": "shell", "value": "bash" }));
        refused("settings.set", json!({ "name": "timezone", "value": "../../etc/shadow" }));
        refused("settings.set", json!({ "name": "timezone", "value": "UTC reboot" }));
        refused("settings.set", json!({ "name": "language", "value": "" }));
        refused("settings.set", json!({ "name": "language", "value": "x".repeat(65) }));
    }

    #[test]
    fn only_disks_and_one_place_reach_the_installer() {
        let_through("install.start", json!({ "disk": "/scheme/disk.pci-0000-61-00.0-nvme/1", "first": 2048, "sectors": 4096 }));
        let_through("install.start", json!({ "disk": "/scheme/disk.pci-0000-61-00.0-nvme/1", "partition": 4 }));
        refused("install.start", json!({ "disk": "/dev/sda", "partition": 4 }));
        refused("install.start", json!({ "disk": "/scheme/disk/../file/x", "partition": 4 }));
        refused("install.start", json!({ "disk": "/scheme/disk.x/1 ; rm", "partition": 4 }));
        refused("install.start", json!({ "disk": "/scheme/disk.x/1", "first": 1, "sectors": 2, "partition": 3 }));
        refused("install.start", json!({ "disk": "/scheme/disk.x/1" }));
        let_through("install.look", json!({ "disk": "/scheme/disk.x/1", "partition": 3 }));
        refused("install.look", json!({ "disk": "/scheme/disk.x/1", "partition": "3; rm" }));
        let_through("install.resize", json!({ "disk": "/scheme/disk.x/1", "partition": 3, "sectors": 2097152 }));
        refused("install.resize", json!({ "disk": "/scheme/disk.x/1", "partition": 3 }));
        refused("install.resize", json!({ "disk": "/dev/nvme0n1", "partition": 3, "sectors": 2097152 }));
        let_through("install.delete", json!({ "disk": "/scheme/disk.x/1", "partition": 3 }));
        refused("install.delete", json!({ "disk": "/scheme/disk.x/1", "partition": -3 }));
        let_through("install.repair", json!({ "disk": "/scheme/disk.x/1", "partition": 3 }));
        refused("install.repair", json!({ "disk": "/dev/sda", "partition": 3 }));
    }

    #[test]
    fn an_update_is_asked_of_root_and_told_from_its_log() {
        let_through("update.check", json!({}));
        let_through("update.start", json!({}));
        let told = ask("update.status", json!({})).expect("the status is read, not asked");
        assert!(told.get("started").is_some() && told.get("lines").is_some());
    }

    #[test]
    fn wireless_names_and_passphrases_have_their_lengths() {
        let_through("wifi.connect", json!({ "ssid": "HeloxNet", "passphrase": "12345678" }));
        let_through("wifi.connect", json!({ "ssid": "Open" }));
        refused("wifi.connect", json!({ "ssid": "", "passphrase": "12345678" }));
        refused("wifi.connect", json!({ "ssid": "x".repeat(33) }));
        refused("wifi.connect", json!({ "ssid": "HeloxNet", "passphrase": "short" }));
        refused("wifi.connect", json!({ "ssid": "HeloxNet", "passphrase": "x".repeat(64) }));
    }

    #[test]
    fn the_volume_is_from_0_to_100_and_unknown_methods_are_refused() {
        refused("sound.volume", json!({ "volume": 101 }));
        refused("sound.volume", json!({ "volume": "loud" }));
        let unknown = ask("system.format", json!({})).expect_err("unknown");
        assert_eq!(unknown.to_string(), "unknown method");
    }

    #[test]
    fn the_sign_in_screen_answers_only_its_own_three() {
        let mut outcome = None;
        for method in ["session.logout", "app.start", "settings.set", "install.start", "wifi.connect", "update.start"] {
            let error = greet(&Request { id: 1, method: method.into(), params: json!({ "name": "files" }) }, &mut outcome).expect_err(method);
            assert_eq!(error.to_string(), "unknown method");
        }
        greet(&Request { id: 1, method: "greeter.reboot".into(), params: Value::Null }, &mut outcome).unwrap();
        assert_eq!(outcome.as_deref(), Some("reboot"));
    }
}
