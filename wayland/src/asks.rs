//! What is asked of a program that runs already: a window of a site installed as an app, or one more browser
//! window. Firefox started a second time would only say that it is running: elsewhere the two find each other
//! through D-Bus, which Redox does not have. Here the second host finds the first by a lock, leaves its request in
//! a file, and ends; the first passes it to its program over a socket that the program listens on
//! (recipe/webdesk/firefox-helox.cfg).

use std::{
    env,
    ffi::c_int,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
};

use crate::pure::{desktop_entry, is_web_app, WebApp};

/// What a person installed from a site, as Firefox wrote it down.
pub fn web_app(id: &str) -> io::Result<WebApp> {
    let no = |why: &str| io::Error::new(io::ErrorKind::NotFound, format!("{id}: {why}"));
    if !is_web_app(id) {
        return Err(no("not the name of a web app"));
    }
    let home = env::var("HOME").map_err(|_| no("no HOME"))?;
    let entry = fs::read_to_string(format!("{home}/.local/share/applications/org.mozilla.firefox.webapp-{id}.desktop"))?;
    desktop_entry(id, &entry).ok_or_else(|| no("no address in its entry"))
}

/// Takes the lock on a file for writing, if nobody has it. By `fcntl`: Redox's `flock` says yes to everyone. Written
/// out because Rust's `libc` does not have it for Redox (the numbers and the order are those of relibc's fcntl.h).
fn locked(file: &File) -> bool {
    #[repr(C)]
    struct Lock {
        kind: i16,
        whence: i16,
        start: i64,
        length: i64,
        owner: c_int,
    }
    extern "C" {
        fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    }
    const F_SETLK: c_int = 6;
    const F_WRLCK: i16 = 1;
    let mut lock = Lock { kind: F_WRLCK, whence: 0, start: 0, length: 1, owner: 0 };
    unsafe { fcntl(file.as_raw_fd(), F_SETLK, &mut lock as *mut Lock) == 0 }
}

pub struct Asks {
    folder: PathBuf,
    /// Held as long as this runs; the system lets it go however it ends.
    _lock: File,
    /// The program's end of the socket, once it listens, and what it was asked before that.
    ear: Option<UnixStream>,
    waiting: Vec<String>,
}

impl Asks {
    /// None: there is a host already, and it was asked.
    pub fn alone_or_ask(app: Option<&WebApp>) -> io::Result<Option<Asks>> {
        let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or_else(|| io::Error::other("no XDG_RUNTIME_DIR"))?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(folder.join("webdesk-wayland.lock"))?;
        if !locked(&lock) {
            let asked = app.map_or("window".to_string(), WebApp::request);
            let mut asks = OpenOptions::new().create(true).append(true).open(folder.join("webdesk-wayland.asks"))?;
            asks.write_all(format!("{asked}\n").as_bytes())?;
            return Ok(None);
        }
        let _ = fs::remove_file(folder.join("webdesk-wayland.asks"));
        Ok(Some(Asks { folder, _lock: lock, ear: None, waiting: Vec::new() }))
    }

    /// The path of the socket the program is to connect to.
    pub fn address(&self) -> PathBuf {
        self.folder.join("webdesk-wayland.program")
    }

    pub fn ears(&self) -> io::Result<UnixListener> {
        let _ = fs::remove_file(self.address());
        UnixListener::bind(self.address())
    }

    pub fn heard_by(&mut self, ear: UnixStream) {
        self.ear = Some(ear);
        self.pass_on();
    }

    /// Now and then: what was asked since the last time goes to the program.
    pub fn pass_on(&mut self) {
        let (asks, taken) = (self.folder.join("webdesk-wayland.asks"), self.folder.join("webdesk-wayland.taken"));
        if fs::rename(&asks, &taken).is_ok() {
            let asked = fs::read_to_string(&taken).unwrap_or_default();
            self.waiting.extend(asked.lines().map(str::to_string));
        }
        let Some(ear) = &mut self.ear else {
            return;
        };
        for asked in self.waiting.drain(..) {
            if let Err(error) = ear.write_all(format!("{asked}\n").as_bytes()) {
                eprintln!("webdesk-wayland: the program was not told \"{asked}\": {error}");
            }
        }
    }
}
