//! Copying and pasting between the program and the rest of the system. Orbital keeps one clipboard for every
//! program, read and written as a file: a letter for what it holds and then the text (`t` for text; `d` for a data
//! URI, as a picture is kept). Text and pictures the program copies are written there; those others copied are
//! offered to the program when its window gets the keys, the moment from which it can paste.

use std::{
    fs::{read, OpenOptions},
    io::{pipe, Read, Write},
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
    thread,
};

use smithay::{
    input::Seat,
    wayland::selection::{
        data_device::{request_data_device_client_selection, set_data_device_selection},
        SelectionHandler, SelectionSource, SelectionTarget,
    },
};

use crate::{
    pure::{wanted_type, Copied, PICTURE_TYPE, TEXT_TYPES},
    state::Host,
};

const ORBITAL: &str = "/scheme/orbital/clipboard";

#[derive(Default)]
pub struct Clipboard {
    /// The program copied something, not yet passed on: the type to ask for it in, when others can use it.
    copied: Option<Option<String>>,
    /// What the program already knows: what it copied, or what it was last offered.
    known: Arc<Mutex<Option<Copied>>>,
}

fn write(copied: &Copied) {
    let written = OpenOptions::new()
        .write(true)
        .open(ORBITAL)
        .and_then(|mut file| file.write_all(&copied.held()));
    if let Err(error) = written {
        eprintln!("webdesk-wayland: what was copied stays in the program: {error}");
    }
}

impl Host {
    /// Passes on what the program copied since the last frame. (When the program says so, Smithay has not yet
    /// taken note of it and cannot be asked for it.) The program writes it when it gets to it, so it is
    /// waited for elsewhere.
    pub fn give_copied(&mut self) {
        let Some(wanted) = self.clipboard.copied.take() else {
            return;
        };
        let known = self.clipboard.known.clone();
        let Some(wanted) = wanted else {
            // Nothing others can paste: better than what was copied before it.
            *known.lock().unwrap() = Some(Copied::Nothing);
            write(&Copied::Nothing);
            return;
        };
        let Ok((mut from, to)) = pipe() else {
            return;
        };
        let picture = wanted == PICTURE_TYPE;
        if request_data_device_client_selection(&self.seat, wanted, OwnedFd::from(to)).is_err() {
            return;
        }
        thread::spawn(move || {
            let mut given = Vec::new();
            if from.read_to_end(&mut given).is_ok() {
                let copied = if picture { Copied::Picture(given) } else { Copied::Text(String::from_utf8_lossy(&given).into_owned()) };
                let mut known = known.lock().unwrap();
                write(&copied);
                *known = Some(copied);
            }
        });
    }

    /// Offers the program what another one copied, if any did since it last looked.
    pub fn take_copied(&mut self) {
        let Ok(held) = read(ORBITAL) else {
            return;
        };
        let copied = Copied::read(&held);
        let (types, given): (&[&str], Vec<u8>) = match &copied {
            Copied::Text(text) => (&TEXT_TYPES, text.clone().into_bytes()),
            Copied::Picture(picture) => (&[PICTURE_TYPE], picture.clone()),
            Copied::Nothing => return,
        };
        {
            let mut known = self.clipboard.known.lock().unwrap();
            if known.as_ref() == Some(&copied) {
                return;
            }
            *known = Some(copied);
        }
        let types = types.iter().map(|name| name.to_string()).collect();
        set_data_device_selection(&self.display, &self.seat, types, given.into());
    }
}

impl SelectionHandler for Host {
    type SelectionUserData = Arc<[u8]>;

    fn new_selection(&mut self, target: SelectionTarget, source: Option<SelectionSource>, _seat: Seat<Self>) {
        if let (SelectionTarget::Clipboard, Some(source)) = (target, source) {
            self.clipboard.copied = Some(wanted_type(&source.mime_types()));
        }
    }

    fn send_selection(
        &mut self,
        _target: SelectionTarget,
        _type: String,
        to: OwnedFd,
        _seat: Seat<Self>,
        given: &Arc<[u8]>,
    ) {
        // The program may read it slowly, and much of it does not fit in the pipe.
        let given = given.clone();
        thread::spawn(move || {
            let _ = std::fs::File::from(to).write_all(&given);
        });
    }
}
