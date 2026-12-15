//! A disk, or a file standing for one, read and written in whole sectors whatever is asked of it.
//!
//! Redox's disks take nothing but whole sectors at sector boundaries, and the libraries that read partition
//! tables and FAT file systems ask for a few bytes here and there. What is asked that way is done by reading
//! the sectors it falls in and, for a write, writing them back changed.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const SECTOR: u64 = 512;

#[derive(Debug)]
pub struct Blocks {
    disk: File,
    size: u64,
    at: u64,
}

impl Blocks {
    pub fn open(path: &Path, to_write: bool) -> io::Result<Blocks> {
        let mut disk = OpenOptions::new().read(true).write(to_write).open(path)?;
        let mut size = disk.metadata()?.len();
        if size == 0 {
            // A disk on Linux says nothing of its size that way: its end is where it can be sought to.
            size = disk.seek(SeekFrom::End(0))?;
        }
        Ok(Blocks { disk, size: size / SECTOR * SECTOR, at: 0 })
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// The whole sectors that hold `length` bytes from where the next read or write begins.
    fn span(&self, length: usize) -> (u64, usize) {
        let first = self.at / SECTOR * SECTOR;
        let last = (self.at + length as u64).next_multiple_of(SECTOR);
        (first, (last - first) as usize)
    }
}

impl Read for Blocks {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = buffer.len().min((self.size - self.at.min(self.size)) as usize);
        if length == 0 {
            return Ok(0);
        }
        let (first, sectors) = self.span(length);
        let mut whole = vec![0u8; sectors];
        self.disk.seek(SeekFrom::Start(first))?;
        self.disk.read_exact(&mut whole)?;
        let skip = (self.at - first) as usize;
        buffer[..length].copy_from_slice(&whole[skip..skip + length]);
        self.at += length as u64;
        Ok(length)
    }
}

impl Write for Blocks {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.at + buffer.len() as u64 > self.size {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "a write past the end of the disk"));
        }
        if buffer.is_empty() {
            return Ok(0);
        }
        let (first, sectors) = self.span(buffer.len());
        let skip = (self.at - first) as usize;
        let mut whole = vec![0u8; sectors];
        // Only what the write does not cover has to be read first.
        if skip != 0 || sectors != buffer.len() {
            self.disk.seek(SeekFrom::Start(first))?;
            self.disk.read_exact(&mut whole)?;
        }
        whole[skip..skip + buffer.len()].copy_from_slice(buffer);
        self.disk.seek(SeekFrom::Start(first))?;
        #[cfg(debug_assertions)]
        power_cut(&mut self.disk, &whole);
        self.disk.write_all(&whole)?;
        self.at += buffer.len() as u64;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.disk.sync_all()
    }
}

/// For the tests (installer/tests/room.rs), and not in what is installed: the power goes at the write
/// numbered by HELOX_CUT_AT, before it or, with HELOX_CUT_HALF, when half of it is on the disk.
#[cfg(debug_assertions)]
fn power_cut(disk: &mut File, whole: &[u8]) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static WRITES: AtomicU32 = AtomicU32::new(0);
    let write = WRITES.fetch_add(1, Ordering::Relaxed);
    let at = std::env::var("HELOX_CUT_AT").ok().and_then(|at| at.parse::<u32>().ok());
    if at == Some(write) {
        if std::env::var_os("HELOX_CUT_HALF").is_some() {
            let _ = disk.write_all(&whole[..(whole.len() / 2) / SECTOR as usize * SECTOR as usize]);
        }
        std::process::exit(99);
    }
}

impl Seek for Blocks {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let wanted = match to {
            SeekFrom::Start(offset) => offset as i128,
            SeekFrom::End(offset) => self.size as i128 + offset as i128,
            SeekFrom::Current(offset) => self.at as i128 + offset as i128,
        };
        if wanted < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a seek to before the beginning of the disk"));
        }
        self.at = wanted as u64;
        Ok(self.at)
    }
}
