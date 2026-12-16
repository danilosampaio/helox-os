//! Helox's entry in the firmware's list of what it can start.
//!
//! The variables of the firmware are read and written as files: the kernel's `/scheme/sys/efivar` on
//! Redox, a folder of the same shape anywhere else (Linux's efivarfs has it). A file is named after the
//! variable and the GUID of whom it belongs to, and holds its attributes, four bytes, and then its data.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};

/// The variables that belong to UEFI itself.
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// Kept when the power goes, seen by what starts the system and by the system.
const ATTRIBUTES: u32 = 1 | 2 | 4;
/// The entries looked at, as many as the boot loader's own search (recipe/bootloader/boot-entry.patch).
const ENTRIES: std::ops::RangeInclusive<u16> = 0..=0xff;

/// What the `nth` Helox of a disk is called in the firmware's list, and its partition in the table.
pub fn name(nth: usize) -> String {
    if nth == 1 { "Helox".into() } else { format!("Helox {nth}") }
}

/// The folder of its loader, in `EFI`.
pub fn folder(nth: usize) -> String {
    if nth == 1 { "helox".into() } else { format!("helox-{nth}") }
}

pub struct Variables(pub PathBuf);

impl Variables {
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}-{GLOBAL}"))
    }

    /// What a variable holds, or nothing when there is none by that name.
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
        match fs::read(self.path(name)) {
            Ok(bytes) => Ok(Some(bytes.get(4..).unwrap_or_default().to_vec())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("{name} could not be read from the firmware")),
        }
    }

    /// Sets a variable, in one write, and reads it back: what the firmware says it took is not taken for
    /// granted.
    fn set(&self, name: &str, data: &[u8]) -> Result<()> {
        let mut bytes = ATTRIBUTES.to_le_bytes().to_vec();
        bytes.extend_from_slice(data);
        let mut options = OpenOptions::new();
        options.write(true);
        // On Redox the file stands for the variable whether or not there is one yet.
        #[cfg(not(target_os = "redox"))]
        options.create(true).truncate(true);
        options.open(self.path(name)).and_then(|mut file| file.write_all(&bytes)).with_context(|| format!("the firmware did not take {name}"))?;
        ensure!(self.get(name)?.as_deref() == Some(data), "the firmware said it took {name} and did not keep it");
        Ok(())
    }

    fn order(&self) -> Result<Vec<u16>> {
        Ok(numbers(&self.get("BootOrder")?.unwrap_or_default()))
    }
}

fn numbers(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect()
}

fn letters(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// The EFI partition the loader is in, as the partition table has it.
pub struct Esp {
    pub number: u32,
    pub first: u64,
    pub sectors: u64,
    pub guid: uuid::Uuid,
}

impl Esp {
    /// The path the firmware is to start: the partition, by its own number, and the file in it. The
    /// firmware looks for that partition on every disk, so the disk is not said.
    fn loader_path(&self, nth: usize) -> Vec<u8> {
        // Media, hard disk; the last two bytes: a GPT table, told apart by a GUID.
        let mut path = vec![4, 1, 42, 0];
        path.extend_from_slice(&self.number.to_le_bytes());
        path.extend_from_slice(&self.first.to_le_bytes());
        path.extend_from_slice(&self.sectors.to_le_bytes());
        path.extend_from_slice(&self.guid.to_bytes_le());
        path.extend_from_slice(&[2, 2]);
        // Media, a file; then the end.
        let file = letters(&format!("\\EFI\\{}\\bootx64.efi", folder(nth)));
        path.extend_from_slice(&[4, 4]);
        path.extend_from_slice(&(4 + file.len() as u16).to_le_bytes());
        path.extend_from_slice(&file);
        path.extend_from_slice(&[0x7f, 0xff, 4, 0]);
        path
    }
}

/// The path an entry names: after its attributes, the length of the path and its description.
fn entry_path(entry: &[u8]) -> Option<&[u8]> {
    let length = usize::from(u16::from_le_bytes(entry.get(4..6)?.try_into().ok()?));
    let description = entry.get(6..)?.chunks_exact(2).position(|letter| letter == [0, 0])?;
    let begin = 6 + (description + 1) * 2;
    entry.get(begin..begin + length)
}

/// A path from the node of its partition on: what comes before (the disk and how it is connected) is there
/// in the entries some programs write and not in others'.
fn from_partition(path: &[u8]) -> &[u8] {
    let mut at = 0;
    while let Some(&[kind, sort, low, high]) = path.get(at..at + 4) {
        if (kind, sort) == (4, 1) {
            return &path[at..];
        }
        let length = usize::from(u16::from_le_bytes([low, high]));
        if length < 4 {
            break;
        }
        at += length;
    }
    path
}

/// Has the firmware know the `nth` loader in `esp`: an entry called "Helox" (or "Helox 2") at the end of the boot order, when
/// there is none that names that file there, and the next start, that one only, through it. The other
/// system stays the one the machine starts by itself. Answers with the entry's number, and whether the next
/// start is to be through it: a firmware may keep the entry and refuse that.
pub fn register(variables: &Variables, esp: &Esp, nth: usize) -> Result<(u16, Result<()>)> {
    let wanted = esp.loader_path(nth);
    let mut order = variables.order()?;
    let mut known = None;
    let mut free = None;
    for number in ENTRIES {
        match variables.get(&format!("Boot{number:04X}"))? {
            Some(entry) if entry_path(&entry).map(from_partition) == Some(&wanted[..]) => {
                known = Some(number);
                break;
            }
            Some(_) => {}
            None if free.is_none() && !order.contains(&number) => free = Some(number),
            None => {}
        }
    }
    let number = match (known, free) {
        (Some(number), _) => number,
        (None, Some(number)) => {
            // Active (1); the length of the path; the name; the path.
            let mut entry = 1u32.to_le_bytes().to_vec();
            entry.extend_from_slice(&(wanted.len() as u16).to_le_bytes());
            entry.extend_from_slice(&letters(&name(nth)));
            entry.extend_from_slice(&wanted);
            variables.set(&format!("Boot{number:04X}"), &entry)?;
            number
        }
        (None, None) => bail!("the firmware's list of entries is full"),
    };
    if !order.contains(&number) {
        order.push(number);
        variables.set("BootOrder", &order.iter().flat_map(|number| number.to_le_bytes()).collect::<Vec<_>>())?;
    }
    Ok((number, variables.set("BootNext", &number.to_le_bytes())))
}

/// Where the firmware's variables are, when this system can reach them.
pub fn variables(named: Option<&str>) -> Option<Variables> {
    match named {
        Some(folder) => Some(Variables(folder.into())),
        None if cfg!(target_os = "redox") => Some(Variables(Path::new("/scheme/sys/efivar").into())),
        None => None,
    }
}
