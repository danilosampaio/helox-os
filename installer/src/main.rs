//! Puts Helox on a disk beside what is already there.
//!
//! It writes in three places of the disk and nowhere else: its partition table, when a partition has to be
//! made in free space; the partition that is to hold Helox; and one new folder in its EFI partition, with
//! the boot loader and the name of the partition it is to start. A second Helox on the same disk gets a
//! folder and an entry of its own, "Helox 2", and the first is left as it is. Then it adds that loader to the firmware's list of what to start. The system is copied from the one that is running (the live image,
//! which Redox keeps in memory), or, for trying this program on another system, from an image file.
//!
//!     helox-install list
//!     helox-install look --disk DISK --partition NUMBER
//!     helox-install resize --disk DISK --partition NUMBER --sectors SECTORS
//!     helox-install delete --disk DISK --partition NUMBER
//!     helox-install install --disk DISK (--free FIRST:SECTORS | --partition NUMBER) [--source FILE[@OFFSET]] [--loader FILE] [--variables FOLDER] [--dry-run]
//!
//! `list` prints, as JSON, every disk with its partitions and its free stretches. `install` prints `name` and
//! what the new system is called in the firmware's list, a line for each step, `copy N` with the percentage while the system is copied, and `done` at the end; anything wrong
//! is a line that begins with `error:` and a status other than zero. Nothing is asked: whoever runs this has
//! asked the person already.
//!
//! `look` says, as JSON, how small another system's partition can be made; `resize` makes it smaller, or as
//! large again as the free space after it allows, with the file system in it: btrfs (btrfs.rs) or ext4 (ext.rs,
//! with ext4's own tools). `repair` mends an ext4 that a power cut left in the middle of that. `delete` takes a
//! partition out of the table. With these the free space for Helox can be made here.
//!
//! The boot entry comes last, when all the rest is on the disk, and a firmware that refuses it does not undo
//! the rest: the line is then `no-entry` and why, instead of `entry` and its number (and `next`, when the
//! next start is to be through it). Helox's boot loader,
//! started once more from the USB stick, makes the entry in that case. Off Redox the firmware is left
//! alone, unless `--variables` names the folder its variables are in.

mod blocks;
mod btrfs;
mod entry;
mod ext;
mod saved;
mod table;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs, process};

use anyhow::{anyhow, bail, ensure, Context, Result};
use fscommon::StreamSlice;
use redoxfs::{Disk, DiskIo, FileSystem};
use serde_json::{json, Value};

use blocks::Blocks;
use btrfs::{Btrfs, Refusal};
use ext::Ext;
use table::{Partition, Table};

/// This program only knows disks of 512-byte sectors, as Redox's own installer does. A disk of another
/// kind has no partition table where it looks, and is refused.
const SECTOR: u64 = 512;
/// Partitions start and end on a megabyte, as every partitioning tool of this century places them.
const ALIGN: u64 = 2048;
/// Room for the system as it comes and for something to be done with it.
const LEAST: u64 = 3 * 1024 * 1024 * 1024 / SECTOR;
/// How many Helox one EFI partition may start, each from a folder of its own.
const MOST: usize = 9;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        Some("list") => list().map(|disks| println!("{disks}")),
        Some("look") => look(&args[1..]).map(|said| println!("{said}")),
        Some("resize") => resize(&args[1..]),
        Some("delete") => delete(&args[1..]),
        Some("install") => install(&args[1..]),
        Some("repair") => repair(&args[1..]),
        Some("record") => record(&args[1..]),
        _ => Err(anyhow!("usage: helox-install list | look --disk DISK --partition NUMBER | resize --disk DISK --partition NUMBER --sectors SECTORS | delete --disk DISK --partition NUMBER | repair --disk DISK --partition NUMBER | record --disk DISK [--partition NUMBER] --to FOLDER | install --disk DISK (--free FIRST:SECTORS | --partition NUMBER) [--source FILE[@OFFSET]] [--loader FILE] [--variables FOLDER] [--dry-run]")),
    };
    if let Err(error) = outcome {
        println!("error: {error:#}");
        process::exit(1);
    }
}

/// The value after a flag, when the flag is there.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1)).map(String::as_str)
}

// ---- what is there ----------------------------------------------------------------------------------

/// The disks of the machine. On Redox they are the numbered entries of the `disk.*` schemes (their
/// partitions have a "p" in the name); the one the running system is kept in is left out. Elsewhere there
/// is nothing to look for: the disk is named when the program is called.
fn disks() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(schemes) = fs::read_dir("/scheme") else { return found };
    for scheme in schemes.flatten() {
        let name = scheme.file_name().to_string_lossy().into_owned();
        if !name.starts_with("disk") || name.starts_with("disk.live") {
            continue;
        }
        let Ok(entries) = fs::read_dir(scheme.path()) else { continue };
        for entry in entries.flatten() {
            let whole = !entry.file_name().to_string_lossy().contains('p');
            if whole && entry.metadata().is_ok_and(|meta| meta.len() > 0) {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

fn list() -> Result<Value> {
    let named = env::args().nth(2).map(PathBuf::from);
    let paths = named.map(|path| vec![path]).unwrap_or_else(disks);
    let mut told = Vec::new();
    for path in paths {
        told.push(match describe(&path) {
            Ok(disk) => disk,
            // A disk that cannot be read as this program reads disks is told of as such, not left out:
            // the person should see that it is there and why nothing can be done with it.
            Err(error) => json!({ "path": path, "unusable": format!("{error:#}") }),
        });
    }
    Ok(json!({ "live": source_in_memory().is_some(), "disks": told }))
}

/// The disk's partitions and its free stretches. The disk is closed again before this returns: Redox lets
/// a disk be open once at a time, so nothing here ever holds it open while something else opens it.
fn read_table(path: &Path) -> Result<(BTreeMap<u32, Partition>, Vec<(u64, u64)>)> {
    let table = Table::read(path)?;
    Ok((table.partitions(), free_stretches(&table)))
}

fn describe(path: &Path) -> Result<Value> {
    let (all, stretches) = read_table(path)?;
    let mut device = Blocks::open(path, false)?;
    let size = device.size();
    let mut partitions = Vec::new();
    for (number, partition) in &all {
        let sectors = partition.sectors();
        partitions.push(json!({
            "number": number,
            "name": partition.name,
            "first": partition.first,
            "sectors": sectors,
            "bytes": sectors * SECTOR,
            "efi": partition.kind == table::EFI,
            "holds": holds(&mut device, partition.first * SECTOR, sectors * SECTOR),
            "interrupted": sectors * SECTOR > 2048 && interrupted(&mut device, partition.first * SECTOR),
        }));
    }
    let free: Vec<Value> = stretches.into_iter().map(|(first, sectors)| json!({ "first": first, "sectors": sectors, "bytes": sectors * SECTOR, "enough": sectors >= LEAST })).collect();
    Ok(json!({ "path": path, "bytes": size, "partitions": partitions, "free": free, "least": LEAST * SECTOR }))
}

/// The free stretches of a megabyte or more, each beginning and ending on a megabyte.
fn free_stretches(table: &Table) -> Vec<(u64, u64)> {
    let mut stretches = Vec::new();
    for (first, sectors) in table.free() {
        let begin = first.next_multiple_of(ALIGN);
        let end = (first + sectors) / ALIGN * ALIGN;
        if end > begin {
            stretches.push((begin, end - begin));
        }
    }
    stretches
}

/// Whether the partition is an ext4 whose shrinking stopped halfway: no system opens it until it is put back.
fn interrupted(device: &mut Blocks, start: u64) -> bool {
    let mut mark = [0u8; 2];
    device.seek(SeekFrom::Start(start + 1080)).is_ok() && device.read_exact(&mut mark).is_ok() && mark == saved::MASK
}

/// What a partition holds, told by the marks file systems leave at fixed places. A guess for the person to
/// read, never a ground for writing anything.
fn holds(device: &mut Blocks, start: u64, length: u64) -> &'static str {
    let mut at = |offset: u64, mark: &[u8]| {
        let mut read = vec![0u8; mark.len()];
        offset + mark.len() as u64 <= length && device.seek(SeekFrom::Start(start + offset)).is_ok() && device.read_exact(&mut read).is_ok() && read == mark
    };
    if at(0, b"RedoxFS\0") {
        "RedoxFS"
    } else if at(1080, &saved::MAGIC) || at(1080, &saved::MASK) {
        "ext"
    } else if at(0x10040, b"_BHRfS_M") {
        "btrfs"
    } else if at(0, b"XFSB") {
        "XFS"
    } else if at(3, b"NTFS    ") {
        "NTFS"
    } else if at(0, b"LUKS\xba\xbe") {
        "LUKS"
    } else if at(4086, b"SWAPSPACE2") {
        "swap"
    } else if at(0x52, b"FAT32") || at(0x36, b"FAT1") {
        "FAT"
    } else {
        "unknown"
    }
}

// ---- making room -------------------------------------------------------------------------------------

/// The partition named by the flags, with the whole table.
fn named(args: &[String]) -> Result<(PathBuf, BTreeMap<u32, Partition>, u32, Partition)> {
    let disk = PathBuf::from(flag(args, "--disk").context("which disk? (--disk)")?);
    let number: u32 = flag(args, "--partition").context("which partition? (--partition)")?.parse().context("--partition takes a number")?;
    let (table, _) = read_table(&disk)?;
    let partition = table.get(&number).context("the disk has no partition of that number")?.clone();
    Ok((disk, table, number, partition))
}

/// Elsewhere than on Redox a disk may be in use by the system that runs: only files stand for disks there.
fn may_change(disk: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "redox") || fs::metadata(disk)?.is_file(), "only a disk in a file is changed on this system");
    Ok(())
}

/// Whether a system was put to sleep onto a swap partition of this disk.
fn asleep(device: &mut Blocks, table: &BTreeMap<u32, Partition>) -> bool {
    table.values().any(|partition| {
        let mut mark = [0u8; 9];
        device.seek(SeekFrom::Start(partition.first * SECTOR + 4086)).is_ok() && device.read_exact(&mut mark).is_ok() && &mark == b"S1SUSPEND"
    })
}

/// A file system whose size can be changed here, whichever it is.
enum Filled {
    Btrfs(Box<Btrfs>),
    Ext(Ext),
}

impl Filled {
    fn size(&self) -> u64 {
        match self {
            Filled::Btrfs(fs) => fs.size,
            Filled::Ext(fs) => fs.size,
        }
    }

    fn least(&self) -> u64 {
        match self {
            Filled::Btrfs(fs) => fs.least(),
            Filled::Ext(fs) => fs.least(),
        }
    }

    fn resize(&mut self, size: u64, partition: u64) -> Result<()> {
        match self {
            Filled::Btrfs(fs) => fs.resize(size, partition),
            Filled::Ext(fs) => fs.resize(size, partition),
        }
    }
}

fn open_filled(disk: &Path, table: &BTreeMap<u32, Partition>, partition: &Partition) -> Result<Filled> {
    let (start, length) = (partition.first * SECTOR, partition.sectors() * SECTOR);
    let mut device = Blocks::open(disk, false)?;
    let kind = holds(&mut device, start, length);
    if kind != "btrfs" && kind != "ext" {
        bail!(Refusal::Unknown);
    }
    if asleep(&mut device, table) {
        bail!(Refusal::Asleep);
    }
    drop(device);
    Ok(if kind == "ext" {
        Filled::Ext(Ext::open(disk, start, length)?)
    } else {
        Filled::Btrfs(Box::new(Btrfs::open(Blocks::open(disk, cfg!(target_os = "redox") || fs::metadata(disk)?.is_file())?, start, length)?))
    })
}

fn look(args: &[String]) -> Result<Value> {
    let (disk, table, _, partition) = named(args)?;
    Ok(match open_filled(&disk, &table, &partition) {
        Ok(Filled::Btrfs(fs)) => json!({ "bytes": partition.sectors() * SECTOR, "least": fs.least(), "in_use": fs.in_use, "given_out": fs.given_out, "moves": false }),
        // Its files are moved to make the room: it takes longer, and the power must not go meanwhile.
        Ok(Filled::Ext(fs)) => json!({ "bytes": partition.sectors() * SECTOR, "least": fs.least(), "in_use": fs.in_use, "moves": true }),
        Err(error) => json!({ "refused": error.downcast_ref::<Refusal>().map_or("damaged", |refusal| refusal.code()), "why": format!("{error:#}") }),
    })
}

/// Writes the table with one partition changed (`None`: taken out), the others as and where they were.
fn change_table(disk: &Path, number: u32, partition: Option<&Partition>) -> Result<()> {
    let mut table = Table::read(disk)?;
    table.set(number, partition)?;
    table.write(disk)
}

/// Makes a partition and the file system in it smaller, or larger again. The file system is never larger
/// than its partition, at any moment (see btrfs.rs and ext.rs for what a power cut finds).
fn resize(args: &[String]) -> Result<()> {
    let (disk, table, number, partition) = named(args)?;
    may_change(&disk)?;
    let sectors: u64 = flag(args, "--sectors").context("how large? (--sectors)")?.parse().context("--sectors takes a number")?;
    let now = partition.sectors();
    let after = partition.first + sectors;
    // Back to where it ended before is always allowed, wherever that was.
    ensure!(sectors > 0 && (sectors >= now || after % ALIGN == 0), "the partition must end on a megabyte");
    let next = table.values().map(|other| other.first).filter(|first| *first > partition.first).min().unwrap_or(u64::MAX);
    let last_usable = Table::read(&disk)?.last_usable();
    ensure!(sectors <= now || (after <= next && after - 1 <= last_usable), "there is no room for that after the partition");

    println!("step look");
    let mut fs = open_filled(&disk, &table, &partition)?;
    let size = sectors * SECTOR / (1 << 20) * (1 << 20);
    ensure!(size >= fs.least(), "the file system in it cannot be made that small");
    let changed = Partition { last: after - 1, ..partition };
    if sectors < now {
        println!("step files");
        // A file system that was smaller than its partition already stays as it is, if it still fits.
        fs.resize(size.min(fs.size()), now * SECTOR)?;
        drop(fs);
        println!("step partition");
        change_table(&disk, number, Some(&changed))?;
    } else {
        if let Filled::Ext(ext) = &fs {
            ext.can_go_back(sectors * SECTOR)?;
        }
        println!("step partition");
        drop(fs);
        change_table(&disk, number, Some(&changed))?;
        println!("step files");
        let table = read_table(&disk)?.0;
        open_filled(&disk, &table, &changed)?.resize(size, sectors * SECTOR)?;
    }
    // Looked at once more, from the beginning, as it is now.
    let (table, _) = read_table(&disk)?;
    let fs = open_filled(&disk, &table, &table[&number])?;
    ensure!(fs.size() <= sectors * SECTOR, "the file system is larger than its partition");
    println!("done");
    Ok(())
}

/// Mends an ext4 file system that a power cut left in the middle of being made smaller.
fn repair(args: &[String]) -> Result<()> {
    let (disk, table, _, partition) = named(args)?;
    may_change(&disk)?;
    let (start, length) = (partition.first * SECTOR, partition.sectors() * SECTOR);
    {
        let mut device = Blocks::open(&disk, false)?;
        ensure!(holds(&mut device, start, length) == "ext", "only an ext4 file system is mended here");
        ensure!(!asleep(&mut device, &table), Refusal::Asleep);
    }
    println!("step repair");
    ext::repair(&disk, start, length)?;
    println!("done");
    Ok(())
}

/// Takes a partition out of the table. What was in it is not wiped, and not to be found again either.
fn delete(args: &[String]) -> Result<()> {
    let (disk, _, number, partition) = named(args)?;
    may_change(&disk)?;
    ensure!(partition.kind != table::EFI, "that is the EFI partition, which the systems of this disk start from");
    println!("step partition");
    change_table(&disk, number, None)?;
    println!("done");
    Ok(())
}

// ---- where the system comes from ----------------------------------------------------------------------

/// The running system's own disk, when it is a live one: Redox's boot loader leaves it in memory and tells
/// the kernel where, and the kernel tells whoever reads its environment.
fn source_in_memory() -> Option<(usize, usize)> {
    let told = fs::read_to_string("/scheme/sys/env").ok()?;
    let of = |name: &str| told.lines().find_map(|line| line.strip_prefix(name)).and_then(|value| usize::from_str_radix(value.trim(), 16).ok()).filter(|value| *value != 0);
    Some((of("DISK_LIVE_ADDR=")?, of("DISK_LIVE_SIZE=")?))
}

/// A disk that is a stretch of memory, read only.
struct InMemory(&'static [u8]);

impl Disk for InMemory {
    unsafe fn read_at(&mut self, block: u64, buffer: &mut [u8]) -> syscall::Result<usize> {
        let offset = (block * redoxfs::BLOCK_SIZE) as usize;
        let Some(wanted) = self.0.get(offset..offset + buffer.len()) else { return Err(syscall::Error::new(syscall::EINVAL)) };
        buffer.copy_from_slice(wanted);
        Ok(buffer.len())
    }

    unsafe fn write_at(&mut self, _block: u64, _buffer: &[u8]) -> syscall::Result<usize> {
        Err(syscall::Error::new(syscall::EINVAL))
    }

    fn size(&mut self) -> syscall::Result<u64> {
        Ok(self.0.len() as u64)
    }
}

#[cfg(target_os = "redox")]
fn map_memory(address: usize, size: usize) -> Result<&'static [u8]> {
    use std::os::fd::AsRawFd;
    let page = syscall::PAGE_SIZE;
    let start = address / page * page;
    let length = (address + size).next_multiple_of(page) - start;
    let memory = File::open("/scheme/memory/physical")?;
    // SAFETY: a read-only view of memory the kernel set aside for the live disk, kept for as long as this
    // program runs.
    let base = unsafe { libredox::call::mmap(libredox::call::MmapArgs { fd: memory.as_raw_fd() as usize, addr: core::ptr::null_mut(), offset: start as u64, length, prot: libredox::flag::PROT_READ, flags: libredox::flag::MAP_SHARED }) }.map_err(|error| anyhow!("the live disk could not be read from memory: {error}"))?;
    Ok(unsafe { std::slice::from_raw_parts((base as *const u8).add(address - start), size) })
}

#[cfg(not(target_os = "redox"))]
fn map_memory(_address: usize, _size: usize) -> Result<&'static [u8]> {
    bail!("only Redox keeps a system in memory to copy from")
}

/// Copies the system from `source` into the new file system, telling how far it is as it goes.
fn copy_system<S: Disk, T: Disk>(source: S, target: &mut FileSystem<T>) -> Result<()> {
    let mut from = FileSystem::open(source, None, None, false).map_err(|error| anyhow!("what is to be copied is not a RedoxFS file system: {error}"))?;
    let used = (from.header.size() - from.allocator().free() * redoxfs::BLOCK_SIZE).max(1);
    let mut shown = u64::MAX;
    redoxfs::clone(&mut from, target, move |copied| {
        let percent = (copied * 100 / used).min(100);
        if percent != shown {
            shown = percent;
            println!("copy {percent}");
        }
    })
    .map_err(|error| anyhow!("the copy stopped: {error}"))?;
    Ok(())
}

// ---- the installation -----------------------------------------------------------------------------------

/// The folder of the EFI partition that is to hold the loader, of `helox`, `helox-2`, `helox-3` and on:
/// answers with its number. Each says in its file `partition` which partition it starts. The one that names
/// `target` is taken again; otherwise the first that is not there, or whose partition is gone. A folder
/// without that file was written before there could be two: it is another Helox's when some other partition
/// holds one that no folder names (`others`: the RedoxFS partitions besides the target).
fn loader_folder<T: fatfs::ReadWriteSeek>(esp: &fatfs::FileSystem<T>, target: Option<uuid::Uuid>, others: &[uuid::Uuid]) -> Result<usize> {
    let root = esp.root_dir();
    let mut folders = Vec::new();
    for nth in 1..=MOST {
        let path = format!("EFI/{}", entry::folder(nth));
        let there = root.open_dir(&path).is_ok();
        let mut text = String::new();
        if there {
            if let Ok(mut file) = root.open_file(&format!("{path}/partition")) {
                file.read_to_string(&mut text)?;
            }
        }
        folders.push((nth, there, text.trim().parse::<uuid::Uuid>().ok()));
    }
    let unnamed = others.iter().any(|other| folders.iter().all(|(_, _, named)| *named != Some(*other)));
    let own = folders.iter().find(|(_, _, named)| named.is_some() && *named == target);
    let free = || {
        folders.iter().find(|(_, there, named)| match named {
            Some(named) => !others.contains(named),
            None => !there || !unnamed,
        })
    };
    own.or_else(free).map(|(nth, _, _)| *nth).context("the EFI partition already starts as many Helox as it can")
}

fn install(args: &[String]) -> Result<()> {
    let disk = PathBuf::from(flag(args, "--disk").context("which disk? (--disk)")?);
    let dry = args.iter().any(|arg| arg == "--dry-run");
    let loader = fs::read(flag(args, "--loader").unwrap_or("/usr/lib/boot/bootloader.efi")).context("the boot loader to put in the EFI partition could not be read")?;
    ensure!(loader.starts_with(b"MZ"), "the boot loader is not a program the firmware can start");

    // Everything that can be found wrong is looked for before the first byte is written.
    let (partitions, stretches) = read_table(&disk).context("the disk cannot be installed to")?;
    let (efi_number, efi) = partitions.iter().find(|(_, partition)| partition.kind == table::EFI).context("the disk has no EFI partition: its firmware starts systems another way, which this program does not set up")?;
    let esp = entry::Esp { number: *efi_number, first: efi.first, sectors: efi.sectors(), guid: efi.guid };
    let efi = (efi.first * SECTOR, (efi.last + 1) * SECTOR);

    let (first, sectors, replaced) = match (flag(args, "--free"), flag(args, "--partition")) {
        (Some(stretch), None) => {
            let (first, sectors) = stretch.split_once(':').and_then(|(first, sectors)| Some((first.parse::<u64>().ok()?, sectors.parse::<u64>().ok()?))).context("--free takes FIRST:SECTORS")?;
            ensure!(first % ALIGN == 0 && sectors % ALIGN == 0, "the new partition must begin and end on a megabyte");
            let inside = stretches.iter().any(|(begin, length)| first >= *begin && first + sectors <= begin + length);
            ensure!(inside, "that stretch of the disk is not free");
            (first, sectors, None)
        }
        (None, Some(number)) => {
            let number: u32 = number.parse().context("--partition takes a number")?;
            let partition = partitions.get(&number).context("the disk has no partition of that number")?;
            ensure!(partition.kind != table::EFI, "that is the EFI partition, which the other systems start from");
            (partition.first, partition.sectors(), Some(partition.guid))
        }
        _ => bail!("where on the disk? (--free FIRST:SECTORS or --partition NUMBER, one of them)"),
    };
    ensure!(sectors >= LEAST, "too small: Helox needs {} MB at least", LEAST * SECTOR / 1024 / 1024);
    // The EFI partition must take the loader: it is opened and measured now, and written at the very end.
    let mut others = Vec::new();
    for partition in partitions.values().filter(|partition| Some(partition.guid) != replaced) {
        let mut signature = [0u8; 8];
        let mut blocks = Blocks::open(&disk, false)?;
        blocks.seek(SeekFrom::Start(partition.first * SECTOR))?;
        blocks.read_exact(&mut signature)?;
        if &signature == redoxfs::SIGNATURE {
            others.push(partition.guid);
        }
    }
    let (room, nth) = {
        let esp = fatfs::FileSystem::new(StreamSlice::new(Blocks::open(&disk, false)?, efi.0, efi.1)?, fatfs::FsOptions::new()).context("the EFI partition is not a FAT file system that can be read")?;
        let stats = esp.stats()?;
        (u64::from(stats.free_clusters()) * u64::from(stats.cluster_size()), loader_folder(&esp, replaced, &others)?)
    };
    let name = entry::name(nth);
    println!("name {name}");
    ensure!(room >= loader.len() as u64 + 64 * 1024, "the EFI partition has no room for one more boot loader");

    println!("plan {} sectors from {first}, {}", sectors, if replaced.is_none() { "a new partition" } else { "over the partition that is there" });
    if dry {
        println!("done (nothing written: --dry-run)");
        return Ok(());
    }

    let guid = replaced.unwrap_or_else(uuid::Uuid::new_v4);
    if replaced.is_none() {
        println!("step partition");
        let mut table = Table::read(&disk)?;
        let number = table.free_number().context("the partition table is full")?;
        table.set(number, Some(&Partition { kind: table::LINUX, guid, first, last: first + sectors - 1, flags: 0, name: name.clone() }))?;
        table.write(&disk)?;
    }

    println!("step system");
    let target = DiskIo(StreamSlice::new(Blocks::open(&disk, true)?, first * SECTOR, (first + sectors) * SECTOR)?);
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let mut system = FileSystem::create(target, None, now.as_secs(), now.subsec_nanos()).map_err(|error| anyhow!("the new file system could not be made: {error}"))?;
    match flag(args, "--source") {
        Some(named) => {
            // An image file, with the place in it where the file system begins: for trying this elsewhere.
            let (file, offset) = named.split_once('@').map_or((named, 0), |(file, offset)| (file, offset.parse().unwrap_or(0)));
            let image = File::open(file).context("the image to copy from could not be opened")?;
            let end = image.metadata()?.len();
            copy_system(DiskIo(StreamSlice::new(image, offset, end)?), &mut system)?;
        }
        None => {
            let (address, size) = source_in_memory().context("this system does not run from a live image, so there is nothing here to copy from")?;
            copy_system(InMemory(map_memory(address, size)?), &mut system)?;
        }
    }
    drop(system);

    println!("step loader");
    {
        let esp = fatfs::FileSystem::new(StreamSlice::new(Blocks::open(&disk, true)?, efi.0, efi.1)?, fatfs::FsOptions::new())?;
        let mut folder = esp.root_dir();
        // Each folder of the way is opened if it is there (whatever its capitals) and made if it is not.
        for name in ["EFI", &entry::folder(nth)] {
            folder = match folder.open_dir(name) {
                Ok(there) => there,
                Err(_) => folder.create_dir(name)?,
            };
        }
        // The partition is named before the loader that asks for it is there.
        for (name, bytes) in [("partition", format!("{guid}\n").as_bytes()), ("bootx64.efi", &loader[..])] {
            let mut file = folder.create_file(name)?;
            file.truncate()?;
            file.write_all(bytes)?;
            file.flush()?;
        }
        drop(folder);
        esp.unmount()?;
    }
    // Everything is on the disk before the firmware is asked for anything.
    Blocks::open(&disk, true)?.flush()?;

    if let Some(variables) = entry::variables(flag(args, "--variables")) {
        println!("step entry");
        match entry::register(&variables, &esp, nth) {
            Ok((number, next)) => {
                println!("entry Boot{number:04X}");
                match next {
                    Ok(()) => println!("next"),
                    Err(error) => println!("no-next {error:#}"),
                }
            }
            Err(error) => println!("no-entry {error:#}"),
        }
    }
    println!("done");
    Ok(())
}

// ---- the record of an installed system, read from another system ---------------------------------------

/// A disk that is only read. Opening a file system writes to it (a new header, at the least); what is
/// written here is kept in memory and read back from there, and the disk itself is never written to.
struct Untouched<D: Disk> {
    disk: D,
    written: BTreeMap<u64, Vec<u8>>,
}

impl<D: Disk> Disk for Untouched<D> {
    unsafe fn read_at(&mut self, block: u64, buffer: &mut [u8]) -> syscall::error::Result<usize> {
        let read = unsafe { self.disk.read_at(block, buffer)? };
        for (nth, part) in buffer.chunks_mut(redoxfs::BLOCK_SIZE as usize).enumerate() {
            if let Some(kept) = self.written.get(&(block + nth as u64)) {
                let length = part.len().min(kept.len());
                part[..length].copy_from_slice(&kept[..length]);
            }
        }
        Ok(read)
    }

    unsafe fn write_at(&mut self, block: u64, buffer: &[u8]) -> syscall::error::Result<usize> {
        for (nth, part) in buffer.chunks(redoxfs::BLOCK_SIZE as usize).enumerate() {
            self.written.insert(block + nth as u64, part.to_vec());
        }
        Ok(buffer.len())
    }

    fn size(&mut self) -> syscall::error::Result<u64> {
        self.disk.size()
    }
}

/// Takes the record that a Helox installed on a disk keeps of its sessions (`/var/helox-record`, see
/// helox-logs.c) out of its partition, as the two files the stick has: `helox.log` and `media.tar` in the
/// folder named, for `read-stick-logs.py FOLDER`. The partition is the one named "Helox", or the one
/// numbered. Run on another system (Linux, as root: a disk is root's to read), while Helox is not running;
/// the disk is opened for reading only.
fn record(args: &[String]) -> Result<()> {
    let disk = PathBuf::from(flag(args, "--disk").ok_or_else(|| anyhow!("which disk? --disk DISK"))?);
    let to = PathBuf::from(flag(args, "--to").ok_or_else(|| anyhow!("where to? --to FOLDER"))?);
    let (table, _) = read_table(&disk)?;
    let wanted = flag(args, "--partition").map(str::parse::<u32>).transpose().context("--partition takes a number")?;
    let (number, partition) = table
        .iter()
        .find(|(number, partition)| wanted.map_or(partition.name == "Helox", |wanted| **number == wanted))
        .ok_or_else(|| anyhow!("no partition named \"Helox\" on {} (name another with --partition NUMBER)", disk.display()))?;
    let (first, end) = (partition.first * SECTOR, (partition.last + 1) * SECTOR);
    let seen = Untouched { disk: DiskIo(StreamSlice::new(Blocks::open(&disk, false)?, first, end)?), written: BTreeMap::new() };
    let mut system = FileSystem::open(seen, None, None, false).map_err(|error| anyhow!("partition {number} holds no RedoxFS file system: {error}"))?;

    let file = system
        .tx(|tx| {
            let folder = tx.find_node(redoxfs::TreePtr::root(), "var")?;
            tx.find_node(folder.ptr(), "helox-record")
        })
        .map_err(|error| anyhow!("no /var/helox-record in partition {number} (the system has kept no record there yet): {error}"))?;
    let size = file.data().size();
    let mut read = |from: u64, length: u64, name: &str| -> Result<Vec<u8>> {
        let mut bytes = vec![0u8; length as usize];
        let mut done = 0usize;
        while done < bytes.len() {
            let upto = (done + (4 << 20)).min(bytes.len());
            let got = system.tx(|tx| tx.read_node(file.ptr(), from + done as u64, &mut bytes[done..upto], 0, 0)).map_err(|error| anyhow!("{name} could not be read: {error}"))?;
            if got == 0 {
                break;
            }
            done += got;
        }
        bytes.truncate(done);
        Ok(bytes)
    };
    // The first sector says where the two lie, as the stick's helox.map does (helox-logs.c).
    let map = String::from_utf8_lossy(&read(0, SECTOR, "the map")?).into_owned();
    let place = |name: &str| -> Option<(u64, u64)> {
        let mut words = map.lines().find(|line| line.starts_with(name))?.split_whitespace().skip(1);
        Some((words.next()?.parse::<u64>().ok()? * SECTOR, words.next()?.parse().ok()?))
    };
    if !map.starts_with("HELOX-MAP-1 ") {
        return Err(anyhow!("/var/helox-record is not a whole record (it was being made when the system ended)"));
    }
    fs::create_dir_all(&to)?;
    for (name, file_name) in [("log ", "helox.log"), ("media ", "media.tar")] {
        let (from, length) = place(name).ok_or_else(|| anyhow!("the record's map does not say where its {file_name} is"))?;
        let bytes = read(from, length.min(size.saturating_sub(from)), file_name)?;
        fs::write(to.join(file_name), bytes)?;
    }
    println!("the record of partition {number} is in {}: read-stick-logs.py takes it from there", to.display());
    Ok(())
}
