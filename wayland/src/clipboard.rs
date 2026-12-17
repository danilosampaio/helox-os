//! Copying and pasting between the program and the rest of the system. Orbital keeps one clipboard for every
//! program, read and written as a file: a letter for what it holds and then the text (`t` for text). Text the
//! program copies is written there; text others copied is offered to the program when its window gets the keys,
//! the moment from which it can paste. What has no text (a picture) stays inside the program.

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
    pure::{copied_text, text_type, TEXT_TYPES},
    state::Host,
};

const ORBITAL: &str = "/scheme/orbital/clipboard";

#[derive(Default)]
pub struct Clipboard {
    /// The program copied something, not yet passed on: the type to ask its text in, when it has text.
    copied: Option<Option<String>>,
    /// The text the program already knows: what it copied, or what it was last offered.
    known: Arc<Mutex<Option<String>>>,
}

fn write(text: &str) {
    let written = OpenOptions::new()
        .write(true)
        .open(ORBITAL)
        .and_then(|mut file| file.write_all(format!("t{text}").as_bytes()));
    if let Err(error) = written {
        eprintln!("webdesk-wayland: what was copied stays in the program: {error}");
    }
}

impl Host {
    /// Passes on what the program copied since the last frame. (When the program says so, Smithay has not yet
    /// taken note of it and cannot be asked for it.) The program writes the text when it gets to it, so it is
    /// waited for elsewhere.
    pub fn give_copied(&mut self) {
        let Some(wanted) = self.clipboard.copied.take() else {
            return;
        };
        let known = self.clipboard.known.clone();
        let Some(wanted) = wanted else {
            // Nothing others can paste: better than the text that was copied before it.
            *known.lock().unwrap() = Some(String::new());
            write("");
            return;
        };
        let Ok((mut from, to)) = pipe() else {
            return;
        };
        if request_data_device_client_selection(&self.seat, wanted, OwnedFd::from(to)).is_err() {
            return;
        }
        thread::spawn(move || {
            let mut text = Vec::new();
            if from.read_to_end(&mut text).is_ok() {
                let text = String::from_utf8_lossy(&text).into_owned();
                let mut known = known.lock().unwrap();
                write(&text);
                *known = Some(text);
            }
        });
    }

    /// Offers the program the text another one copied, if any did since it last looked.
    pub fn take_copied(&mut self) {
        let Some(text) = read(ORBITAL).ok().as_deref().and_then(copied_text) else {
            return;
        };
        {
            let mut known = self.clipboard.known.lock().unwrap();
            if known.as_ref() == Some(&text) {
                return;
            }
            *known = Some(text.clone());
        }
        let types = TEXT_TYPES.iter().map(|name| name.to_string()).collect();
        set_data_device_selection(&self.display, &self.seat, types, text.into());
    }
}

impl SelectionHandler for Host {
    type SelectionUserData = Arc<str>;

    fn new_selection(&mut self, target: SelectionTarget, source: Option<SelectionSource>, _seat: Seat<Self>) {
        if let (SelectionTarget::Clipboard, Some(source)) = (target, source) {
            self.clipboard.copied = Some(text_type(&source.mime_types()));
        }
    }

    fn send_selection(
        &mut self,
        _target: SelectionTarget,
        _type: String,
        to: OwnedFd,
        _seat: Seat<Self>,
        text: &Arc<str>,
    ) {
        // The program may read it slowly, and a long text does not fit in the pipe.
        let text = text.clone();
        thread::spawn(move || {
            let _ = std::fs::File::from(to).write_all(text.as_bytes());
        });
    }
}
