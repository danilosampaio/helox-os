//! Makes a btrfs file system that nobody has mounted smaller, or as large as it was, without moving any of
//! its data.
//!
//! btrfs gives out the device in pieces ("chunks", a gigabyte each as a rule) and keeps a list of them. It
//! takes them from the beginning, so a file system that never was full leaves the end of its device alone,
//! and what comes after its last piece can be taken away by changing one number: the device's size, kept in
//! the device's item of the chunk tree and in the superblock. btrfs's own tools only do this on a mounted
//! file system (`mkfs.btrfs --shrink` does the same at making time).
//!
//! The order of the writes is what makes a power cut harmless at any moment. Linux mounts a file system
//! whose superblock says more than the device's item, and refuses the contrary; and refuses a device's item
//! that says more than the partition has. So, to shrink: the item (one copy, then the other), the
//! superblocks, and only then, by the caller, the partition; to grow back, the other way round.
//!
//! Everything read is checked against its checksum and against the rest, and whatever is not plainly
//! understood is a refusal.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom, Write};

use anyhow::{ensure, Result};

use crate::blocks::Blocks;

const SUPERBLOCKS: [u64; 3] = [64 << 10, 64 << 20, 256 << 30];
const SUPERBLOCK: usize = 4096;
const MAGIC: &[u8; 8] = b"_BHRfS_M";
/// The device's item, as it lies in a superblock.
const SUPER_DEVICE: usize = 201;
const SYSTEM_CHUNKS: usize = 811;

const TYPE_ROOT_ITEM: u8 = 132;
const TYPE_DEVICE_EXTENT: u8 = 204;
const TYPE_DEVICE_ITEM: u8 = 216;
const TYPE_CHUNK_ITEM: u8 = 228;
const DEVICE_TREE: u64 = 4;

/// Features that change how things lie on the disk in ways that matter here: those known not to are listed,
/// and any other (several devices in stripes, zoned disks, the newest trees) is a refusal.
const FEATURES_KNOWN: u64 = 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x20 | 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1_0000;
const READ_FEATURES_KNOWN: u64 = 0x1 | 0x2 | 0x4 | 0x8;
/// Flags of a superblock that say nothing is going on: each written once more marks its blocks so.
const FLAG_WRITTEN: u64 = 1;

/// Left free after the last piece that is given out: the file system can then still take pieces for its
/// own records (two of a gigabyte) however full the rest is.
const SLACK: u64 = 2 << 30;
const MIB: u64 = 1 << 20;

/// Why a file system is left alone, for the person to be told in their language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Its last session did not end properly: there are changes waiting to be taken in.
    Unclean,
    /// It spans several disks.
    SeveralDevices,
    /// It uses something this program does not know.
    Unknown,
    /// Something in it does not agree with the rest.
    Damaged,
    /// It keeps a single copy of its own records (made on an SSD by tools older than 2021): a write cut in
    /// the middle by the power would have no other copy to fall back on.
    SingleCopy,
    /// A system sleeps on this disk, its memory written to it: it would wake to another file system than
    /// the one it remembers.
    Asleep,
    /// It says of itself that it has errors (ext4).
    Errors,
    /// Making it smaller was stopped in the middle (ext4): `repair` puts it back as it was.
    Interrupted,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Unclean => "unclean",
            Refusal::SeveralDevices => "several",
            Refusal::Unknown => "unknown",
            Refusal::Damaged => "damaged",
            Refusal::SingleCopy => "single",
            Refusal::Asleep => "asleep",
            Refusal::Errors => "errors",
            Refusal::Interrupted => "interrupted",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::Unclean => "the file system was not left properly: start its system and shut it down, then try again",
            Refusal::SeveralDevices => "the file system spans several disks",
            Refusal::Unknown => "the file system uses something this program does not know",
            Refusal::Damaged => "the file system does not agree with itself",
            Refusal::SingleCopy => "the file system keeps a single copy of its own records",
            Refusal::Asleep => "a system on this disk was put to sleep (hibernated): start it and shut it down, then try again",
            Refusal::Errors => "the file system has errors that have to be mended first",
            Refusal::Interrupted => "making the file system smaller was interrupted: it has to be put back as it was first",
        })
    }
}
impl std::error::Error for Refusal {}

struct Chunk {
    length: u64,
    /// Where its copies are on the device.
    places: Vec<u64>,
}

pub struct Btrfs {
    disk: Blocks,
    /// Where the partition begins on the disk.
    start: u64,
    node_size: usize,
    sector_size: u64,
    generation: u64,
    tree_uuid: [u8; 16],
    chunks: BTreeMap<u64, Chunk>,
    /// The leaf of the chunk tree with the device's item, and where in it the item is.
    device_item: (u64, usize),
    /// The size of the device, as the file system has it now (the superblock's word).
    pub size: u64,
    /// Whether every place that says the size says that one. One of ours that the power cut short leaves
    /// them apart, in a way Linux mounts: done again, it is brought to its end.
    whole: bool,
    /// What is given out, and what of that is in use.
    pub given_out: u64,
    pub in_use: u64,
    /// Where the last piece that is given out ends.
    pub last_piece_ends: u64,
}

pub fn crc32c(bytes: &[u8]) -> u32 {
    const fn table() -> [u32; 256] {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0x82F6_3B78 } else { crc >> 1 };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    }
    const TABLE: [u32; 256] = table();
    !bytes.iter().fold(!0u32, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The first four bytes of a superblock or a tree block are the checksum of what comes after 32.
fn sealed(bytes: &[u8]) -> bool {
    u32_at(bytes, 0) == Some(crc32c(&bytes[32..]))
}
fn seal(bytes: &mut [u8]) {
    let sum = crc32c(&bytes[32..]);
    bytes[..4].copy_from_slice(&sum.to_le_bytes());
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    object: u64,
    kind: u8,
    offset: u64,
}

fn key_at(bytes: &[u8], at: usize) -> Option<Key> {
    Some(Key { object: u64_at(bytes, at)?, kind: *bytes.get(at + 8)?, offset: u64_at(bytes, at + 9)? })
}

/// A chunk's item: its length, its kind, and where each copy is (the device's number and the place there).
fn chunk_at(bytes: &[u8], at: usize, device: u64) -> Option<(Chunk, usize)> {
    let length = u64_at(bytes, at)?;
    let copies = usize::from(u16_at(bytes, at + 44)?);
    let mut places = Vec::new();
    for copy in 0..copies {
        let stripe = at + 48 + 32 * copy;
        if u64_at(bytes, stripe)? != device {
            return None;
        }
        places.push(u64_at(bytes, stripe + 8)?);
    }
    (length > 0 && !places.is_empty()).then_some((Chunk { length, places }, 48 + 32 * copies))
}

impl Btrfs {
    /// Reads what there is to know of the file system in the partition that begins at `start` and has
    /// `partition` bytes. Nothing is written.
    pub fn open(disk: Blocks, start: u64, partition: u64) -> Result<Btrfs> {
        let mut fs = Btrfs { disk, start, node_size: 0, sector_size: 0, generation: 0, tree_uuid: [0; 16], chunks: BTreeMap::new(), device_item: (0, 0), size: 0, whole: true, given_out: 0, in_use: 0, last_piece_ends: 0 };
        let plain = fs.read(SUPERBLOCKS[0], SUPERBLOCK)?;
        ensure!(plain[64..72] == *MAGIC, "no btrfs file system there");
        ensure!(u16_at(&plain, 196) == Some(0), Refusal::Unknown); // another checksum than crc32c
        let head = fs.superblock(SUPERBLOCKS[0])?.ok_or(Refusal::Damaged)?;
        let head = &head[..];
        let number = |at| u64_at(head, at).ok_or(Refusal::Damaged);

        ensure!(number(188)? & !FEATURES_KNOWN == 0 && number(180)? & !READ_FEATURES_KNOWN == 0, Refusal::Unknown);
        ensure!(number(136)? == 1, Refusal::SeveralDevices);
        ensure!(number(56)? & !FLAG_WRITTEN == 0, Refusal::Unknown); // an error seen, a seed, a copy being made
        ensure!(number(96)? == 0, Refusal::Unclean); // a log of changes to be taken in at the next start
        let metadata_uuid = number(188)? & 0x400 != 0;
        fs.tree_uuid = head[if metadata_uuid { 571..587 } else { 32..48 }].try_into()?;
        fs.generation = number(72)?;
        fs.sector_size = u64::from(u32_at(head, 144).ok_or(Refusal::Damaged)?);
        fs.node_size = u32_at(head, 148).ok_or(Refusal::Damaged)? as usize;
        ensure!(fs.sector_size.is_power_of_two() && (4096..=65536).contains(&fs.sector_size), Refusal::Unknown);
        ensure!(fs.node_size.is_power_of_two() && (4096..=65536).contains(&fs.node_size), Refusal::Unknown);

        let device = number(SUPER_DEVICE)?;
        fs.size = number(SUPER_DEVICE + 8)?;
        fs.given_out = number(SUPER_DEVICE + 16)?;
        fs.in_use = number(120)?;
        ensure!(number(112)? == fs.size && fs.size <= partition, Refusal::Damaged);

        // The chunks the file system's own records are in, to find the tree that has all the others.
        let length = u32_at(head, 160).ok_or(Refusal::Damaged)? as usize;
        let mut at = SYSTEM_CHUNKS;
        while at < SYSTEM_CHUNKS + length {
            let key = key_at(head, at).ok_or(Refusal::Damaged)?;
            let (chunk, size) = chunk_at(head, at + 17, device).ok_or(Refusal::Unknown)?;
            fs.chunks.insert(key.offset, chunk);
            at += 17 + size;
        }
        let (chunk_root, chunk_level) = (number(88)?, head[199]);
        let (root, level) = (number(80)?, head[198]);

        let mut found = None;
        let mut pieces = BTreeSet::new();
        let mut chunks = Vec::new();
        fs.walk(chunk_root, chunk_level, &mut |leaf, block, key, at, _| {
            if key.kind == TYPE_DEVICE_ITEM {
                ensure!(found.is_none() && key.offset == device, Refusal::SeveralDevices);
                found = Some((leaf, at, u64_at(block, at), u64_at(block, at + 8), u64_at(block, at + 16)));
            } else if key.kind == TYPE_CHUNK_ITEM {
                let (chunk, _) = chunk_at(block, at, device).ok_or(Refusal::Unknown)?;
                chunks.push((key.offset, chunk));
            }
            Ok(())
        })?;
        let (leaf, at, its_number, its_size, its_given_out) = found.ok_or(Refusal::Damaged)?;
        ensure!((its_number, its_given_out) == (Some(device), Some(fs.given_out)), Refusal::Damaged);
        ensure!(its_size.is_some_and(|size| size <= fs.size), Refusal::Damaged);
        fs.device_item = (leaf, at);
        fs.chunks.extend(chunks);
        ensure!(fs.places(leaf)?.len() >= 2, Refusal::SingleCopy);
        for place in fs.places(leaf)? {
            let copy = fs.read(place, fs.node_size)?;
            fs.whole &= sealed(&copy) && u64_at(&copy, at + 8) == Some(fs.size);
        }
        for at in &SUPERBLOCKS[1..] {
            if at + SUPERBLOCK as u64 <= fs.size {
                fs.whole &= fs.superblock(*at)?.is_some_and(|copy| u64_at(&copy, 112) == Some(fs.size));
            }
        }

        // The list of pieces given out, and whether it says what the chunks say.
        let mut device_tree = None;
        fs.walk(root, level, &mut |_, block, key, at, _| {
            if key.object == DEVICE_TREE && key.kind == TYPE_ROOT_ITEM {
                device_tree = Some((u64_at(block, at + 176).ok_or(Refusal::Damaged)?, *block.get(at + 238).ok_or(Refusal::Damaged)?));
            }
            Ok(())
        })?;
        let (device_root, device_level) = device_tree.ok_or(Refusal::Damaged)?;
        let mut total = 0;
        fs.walk(device_root, device_level, &mut |_, block, key, at, _| {
            if key.kind == TYPE_DEVICE_EXTENT {
                let (chunk, length) = (u64_at(block, at + 16).ok_or(Refusal::Damaged)?, u64_at(block, at + 24).ok_or(Refusal::Damaged)?);
                ensure!(key.object == device, Refusal::SeveralDevices);
                total += length;
                pieces.insert((chunk, key.offset, length));
            }
            Ok(())
        })?;
        let mut expected = BTreeSet::new();
        for (logical, chunk) in &fs.chunks {
            for place in &chunk.places {
                // Pieces of copies in stripes are shorter than their chunk: not laid out here.
                expected.insert((*logical, *place, chunk.length));
            }
        }
        ensure!(pieces == expected && total == fs.given_out, Refusal::Damaged);
        fs.last_piece_ends = pieces.iter().map(|(_, place, length)| place + length).max().unwrap_or(0);
        ensure!(fs.last_piece_ends <= fs.size, Refusal::Damaged);
        Ok(fs)
    }

    /// The least this file system can be made, in whole megabytes.
    pub fn least(&self) -> u64 {
        (self.last_piece_ends + SLACK).next_multiple_of(MIB).min(self.size)
    }

    fn read(&mut self, at: u64, length: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; length];
        self.disk.seek(SeekFrom::Start(self.start + at))?;
        self.disk.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Writes, makes it last, and reads it back.
    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<()> {
        self.disk.seek(SeekFrom::Start(self.start + at))?;
        self.disk.write_all(bytes)?;
        self.disk.flush()?;
        ensure!(self.read(at, bytes.len())? == bytes, "the disk did not keep what was written to it");
        Ok(())
    }

    /// A superblock, when there is a sound one at that place.
    fn superblock(&mut self, at: u64) -> Result<Option<Vec<u8>>> {
        let bytes = self.read(at, SUPERBLOCK)?;
        Ok((bytes[64..72] == *MAGIC && sealed(&bytes) && u64_at(&bytes, 48) == Some(at)).then_some(bytes))
    }

    fn places(&self, logical: u64) -> Result<Vec<u64>> {
        let (first, chunk) = self.chunks.range(..=logical).next_back().ok_or(Refusal::Damaged)?;
        ensure!(logical + self.node_size as u64 <= first + chunk.length, Refusal::Damaged);
        Ok(chunk.places.iter().map(|place| place + logical - first).collect())
    }

    /// A block of a tree: the first copy that is sound.
    fn block(&mut self, logical: u64, level: u8) -> Result<Vec<u8>> {
        for place in self.places(logical)? {
            let bytes = self.read(place, self.node_size)?;
            let items = u32_at(&bytes, 96).unwrap_or(u32::MAX) as usize;
            let each = if level == 0 { 25 } else { 33 };
            if sealed(&bytes) && u64_at(&bytes, 48) == Some(logical) && bytes[32..48] == self.tree_uuid && bytes[100] == level && u64_at(&bytes, 80).is_some_and(|generation| generation <= self.generation) && 101 + items * each <= self.node_size {
                return Ok(bytes);
            }
        }
        Err(Refusal::Damaged.into())
    }

    /// Goes through the items of a tree, in order: the leaf, its bytes, the item's key, where it lies and
    /// how long it is.
    fn walk(&mut self, logical: u64, level: u8, each: &mut dyn FnMut(u64, &[u8], Key, usize, usize) -> Result<()>) -> Result<()> {
        ensure!(level < 8, Refusal::Damaged);
        let block = self.block(logical, level)?;
        let items = u32_at(&block, 96).ok_or(Refusal::Damaged)? as usize;
        for item in 0..items {
            if level > 0 {
                let below = u64_at(&block, 101 + 33 * item + 17).ok_or(Refusal::Damaged)?;
                self.walk(below, level - 1, each)?;
            } else {
                let at = 101 + 25 * item;
                let key = key_at(&block, at).ok_or(Refusal::Damaged)?;
                let (offset, length) = (u32_at(&block, at + 17).ok_or(Refusal::Damaged)? as usize, u32_at(&block, at + 21).ok_or(Refusal::Damaged)? as usize);
                ensure!(101 + offset + length <= self.node_size, Refusal::Damaged);
                each(logical, &block, key, 101 + offset, length)?;
            }
        }
        Ok(())
    }

    /// Gives the file system another size, within what its partition has (`partition`, in bytes).
    pub fn resize(&mut self, size: u64, partition: u64) -> Result<()> {
        ensure!(size % MIB == 0 && size % self.sector_size == 0, "the new size must be in whole megabytes");
        ensure!(size >= self.least(), "the file system cannot be made that small");
        ensure!(size <= partition, "the file system cannot be larger than its partition");
        if size == self.size && self.whole {
            return Ok(());
        }
        if size <= self.size {
            self.set_item(size)?;
            self.set_superblocks(size)?;
        } else {
            self.set_superblocks(size)?;
            self.set_item(size)?;
        }
        self.size = size;
        self.whole = true;
        Ok(())
    }

    fn set_item(&mut self, size: u64) -> Result<()> {
        let (leaf, at) = self.device_item;
        let mut block = self.block(leaf, 0)?;
        block[at + 8..at + 16].copy_from_slice(&size.to_le_bytes());
        seal(&mut block);
        for place in self.places(leaf)? {
            self.write(place, &block)?;
        }
        Ok(())
    }

    /// The superblock and its copies, each the same but for the place it says it is in, as btrfs writes them.
    fn set_superblocks(&mut self, size: u64) -> Result<()> {
        let mut head = self.superblock(SUPERBLOCKS[0])?.ok_or(Refusal::Damaged)?;
        head[112..120].copy_from_slice(&size.to_le_bytes());
        head[SUPER_DEVICE + 8..SUPER_DEVICE + 16].copy_from_slice(&size.to_le_bytes());
        for at in SUPERBLOCKS {
            if at + SUPERBLOCK as u64 <= size {
                head[48..56].copy_from_slice(&at.to_le_bytes());
                seal(&mut head);
                self.write(at, &head)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_checksum_is_the_one_btrfs_uses() {
        assert_eq!(super::crc32c(b"123456789"), 0xE306_9283);
    }
}
