//! Makes an ext4 file system (ext2 and ext3 too) that nobody has mounted smaller, or larger again, with ext4's
//! own tools.
//!
//! ext4 spreads its files over the whole device, so making room at its end means moving what is there: files,
//! directories, the numbers they go by. That is `resize2fs`'s work, with `e2fsck` to say first that the file
//! system is sound (recipe/helox-e2fsprogs). They are given the disk, where the partition begins in it
//! (`?offset=`) and how long it is (E2FS_PARTITION_BYTES, our change to them).
//!
//! Stopped in the middle, `resize2fs` can leave what `e2fsck` does not put together again: in one of two
//! layouts tried, two cuts of sixteen cost thousands of files their names. So what it writes over is copied
//! first, and a move that was stopped is taken back (saved.rs). The same copies undo a move that ended.
//! vmtest/ext4-linux.sh stops it all along the way and has Linux judge what is left.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, ensure, Context, Result};

use crate::blocks::Blocks;
use crate::btrfs::Refusal;
use crate::saved::{Saved, MAGIC, MASK};

const SUPERBLOCK: u64 = 1024;
const MIB: u64 = 1 << 20;
/// Left free in it, so that the system it belongs to goes on working.
const SLACK: u64 = 2 << 30;

const STATE_CLEAN: u16 = 1;
const STATE_ERRORS: u16 = 2;
/// The journal has changes that were not taken in (INCOMPAT_RECOVER), or is itself what is on this device.
const NEEDS_RECOVERY: u32 = 0x4;
const JOURNAL_DEVICE: u32 = 0x8;
/// Space given out in pieces of several blocks (RO_COMPAT_BIGALLOC), which resize2fs itself calls untried.
const BIGALLOC: u32 = 0x200;

pub struct Ext {
    disk: PathBuf,
    /// Where the partition begins on the disk, and how long it is.
    start: u64,
    partition: u64,
    pub size: u64,
    pub in_use: u64,
    least: u64,
}

/// Where the two programs are: in the image, or where a test says.
fn tool(name: &str) -> PathBuf {
    std::env::var_os("HELOX_E2FS").map_or_else(|| PathBuf::from("/usr/libexec/helox"), PathBuf::from).join(name)
}

fn number(bytes: &[u8], at: usize, length: usize) -> u64 {
    bytes[at..at + length].iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte))
}

/// Starts one of the tools on the partition: how it ended, and what it said.
fn run(name: &str, flags: &[&str], disk: &Path, start: u64, partition: u64, rest: &[&str], save: bool) -> Result<(i32, String)> {
    let mut command = Command::new(tool(name));
    if save {
        command.env("E2FS_SAVE", "1");
    }
    let out = command
        .args(flags)
        .arg(format!("{}?offset={start}", disk.display()))
        .args(rest)
        .env("E2FS_PARTITION_BYTES", partition.to_string())
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("{name} could not be started"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Ok((out.status.code().unwrap_or(-1), said))
}

/// The last thing a tool said that is worth telling.
fn last_word(said: &str) -> &str {
    said.lines().rev().map(str::trim).find(|line| !line.is_empty() && !line.contains("not implemented")).unwrap_or("nothing said")
}

impl Ext {
    pub fn open(disk: &Path, start: u64, partition: u64) -> Result<Ext> {
        let mut superblock = [0u8; 1024];
        {
            // Let go again before the tools start: Redox's disks are opened by one at a time.
            let mut device = Blocks::open(disk, false)?;
            device.seek(SeekFrom::Start(start + SUPERBLOCK))?;
            device.read_exact(&mut superblock)?;
        }
        ensure!(superblock[56..58] != MASK, Refusal::Interrupted);
        ensure!(superblock[56..58] == MAGIC, Refusal::Unknown);
        let incompatible = number(&superblock, 96, 4) as u32;
        ensure!(incompatible & JOURNAL_DEVICE == 0 && number(&superblock, 100, 4) as u32 & BIGALLOC == 0, Refusal::Unknown);
        let state = number(&superblock, 58, 2) as u16;
        ensure!(state & STATE_ERRORS == 0, Refusal::Errors);
        ensure!(state & STATE_CLEAN != 0 && incompatible & NEEDS_RECOVERY == 0, Refusal::Unclean);

        let shift = number(&superblock, 24, 4);
        ensure!(shift <= 6, Refusal::Damaged);
        let block = 1024u64 << shift;
        let wide = |low: usize, high: usize| if incompatible & 0x80 != 0 { number(&superblock, high, 4) << 32 | number(&superblock, low, 4) } else { number(&superblock, low, 4) };
        let (blocks, free) = (wide(4, 0x150), wide(12, 0x158));
        let size = blocks.checked_mul(block).filter(|size| *size <= partition && free <= blocks).context(Refusal::Damaged)?;
        let in_use = (blocks - free) * block;

        // As small as resize2fs reckons it could be, with room to spare: it works with that too, and slower
        // the less there is.
        let (ended, said) = run("resize2fs", &["-P"], disk, start, partition, &[], false)?;
        let fewest: Option<u64> = said.lines().find_map(|line| line.rsplit_once(": ").filter(|(what, _)| what.starts_with("Estimated minimum size")).and_then(|(_, number)| number.trim().parse().ok()));
        let Some(fewest) = fewest.filter(|_| ended == 0) else { bail!(Refusal::Unknown) };
        let least = (fewest.saturating_mul(block).max(in_use) + SLACK).next_multiple_of(MIB).min(size);
        Ok(Ext { disk: disk.to_owned(), start, partition, size, in_use, least })
    }

    pub fn least(&self) -> u64 {
        self.least
    }

    /// Looks through the whole file system without writing to it: nothing is moved in one that is not sound.
    fn sound(&self) -> Result<()> {
        let (ended, said) = run("e2fsck", &["-f", "-n"], &self.disk, self.start, self.partition, &[], false)?;
        match ended {
            0 => Ok(()),
            4 | 12 => bail!(Refusal::Errors),
            _ => bail!("e2fsck ended with {ended}: {}", last_word(&said)),
        }
    }

    /// Whether it can be made as large as it was, in a partition of that many bytes again: only right after
    /// it was made smaller, while nothing has used it. (Its own system makes it larger at any time, mounted.)
    pub fn can_go_back(&self, partition: u64) -> Result<()> {
        let saved = Saved::find(Blocks::open(&self.disk, false)?, self.start, partition)?;
        let fresh = saved.map(|mut saved| saved.untouched_since()).transpose()?;
        ensure!(fresh == Some(true), "it was used since it was made smaller: its own system can make it larger (resize2fs)");
        Ok(())
    }

    /// Makes it `size` bytes long, in a partition of `partition` bytes: smaller, or as it was before that.
    pub fn resize(&mut self, size: u64, partition: u64) -> Result<()> {
        ensure!(size <= partition, "the file system would be larger than its partition");
        if size == self.size {
            return Ok(());
        }
        self.partition = partition;
        if size > self.size {
            self.can_go_back(partition)?;
            return self.back();
        }
        self.sound()?;
        Saved::forget_all(&self.disk, self.start, partition)?;
        // -f: the check it would ask for was done above.
        let (ended, said) = run("resize2fs", &["-f"], &self.disk, self.start, partition, &[&format!("{}K", size / 1024)], true)?;
        if ended != 0 {
            // Stopped by itself, before anything was written over or after: either way, as it was.
            if masked(&self.disk, self.start)? {
                self.back()?;
            }
            bail!("resize2fs ended with {ended}, and the file system is as it was: {}", last_word(&said));
        }
        let mut saved = Saved::find(Blocks::open(&self.disk, true)?, self.start, partition)?.context("what was copied is not to be found")?;
        saved.finish()?;
        drop(saved);
        if let Err(error) = self.sound() {
            self.back()?;
            bail!("the result was not sound ({error:#}), and the file system is as it was");
        }
        self.size = size;
        Ok(())
    }

    fn back(&mut self) -> Result<()> {
        put_back(&self.disk, self.start, self.partition)?;
        self.sound()
    }
}

fn masked(disk: &Path, start: u64) -> Result<bool> {
    let mut magic = [0u8; 2];
    let mut device = Blocks::open(disk, false)?;
    device.seek(SeekFrom::Start(start + SUPERBLOCK + 56))?;
    device.read_exact(&mut magic)?;
    Ok(magic == MASK)
}

fn put_back(disk: &Path, start: u64, partition: u64) -> Result<()> {
    let mut saved = Saved::find(Blocks::open(disk, true)?, start, partition)?.context("the copies of what was written over are not to be found")?;
    saved.roll_back()
}

/// Puts a file system back that was left in the middle of being made smaller; or, for one with errors of
/// another origin, does what `e2fsck` does with every question answered yes.
pub fn repair(disk: &Path, start: u64, partition: u64) -> Result<()> {
    if masked(disk, start)? {
        put_back(disk, start, partition)?;
        let (ended, said) = run("e2fsck", &["-f", "-n"], disk, start, partition, &[], false)?;
        ensure!(ended == 0, "put back, and not sound: {}", last_word(&said));
        return Ok(());
    }
    let (ended, said) = run("e2fsck", &["-f", "-y"], disk, start, partition, &[], false)?;
    // 1: mended; 2: mended, and the system that uses it should start again, which nobody does here.
    ensure!((0..=3).contains(&ended), "e2fsck ended with {ended}: {}", last_word(&said));
    let (ended, said) = run("e2fsck", &["-f", "-n"], disk, start, partition, &[], false)?;
    ensure!(ended == 0, "it still has errors: {}", last_word(&said));
    Ok(())
}
