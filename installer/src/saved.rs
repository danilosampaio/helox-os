//! The blocks of an ext4 file system that making it smaller wrote over, put back.
//!
//! `resize2fs`, as Helox builds it (recipe/helox-e2fsprogs, resize/saved.c), copies every block that was in use
//! before it first writes over it, to free blocks beyond the file system's new end, where it never writes; and
//! it masks the superblock's magic number first, so that whatever starts after a power cut sees no file system
//! there, and neither uses nor mends it. So the number tells where things stand:
//!
//! - masked: the move was stopped. `roll_back` puts every block back, the number last.
//! - as it should be: the move ended (or never began), and the copies are of no use any more, except to undo
//!   it while nothing has used the file system since: `finish` notes what its superblock was then.
//!
//! Every order of writes here is one that can be stopped anywhere and done again.

use std::io::{Read, Seek, SeekFrom, Write};

use anyhow::{ensure, Context, Result};

use crate::blocks::Blocks;
use crate::btrfs::crc32c;

pub const MAGIC: [u8; 2] = [0x53, 0xEF];
pub const MASK: [u8; 2] = *b"HX";
const SUPERBLOCK: u64 = 1024;
const MAGIC_AT: usize = 56;
const SECTOR: usize = 512;

const HEADER: usize = 65536;
const NOTE: usize = 4096;
/// The header is at one of these places, counted from the partition's end.
const STEP: u64 = 16 << 20;
const PLACES: u64 = 256;
const CHUNK: usize = 64;
const RECORD_CRC: usize = 548;

pub struct Saved {
    disk: Blocks,
    start: u64,
    /// Where the header is, from the partition's beginning.
    at: u64,
    block: u64,
    pub old_size: u64,
    nonce: u64,
    /// The stretches the copies are in, in blocks.
    stretches: Vec<(u64, u64)>,
}

fn number(bytes: &[u8], at: usize, length: usize) -> u64 {
    bytes[at..at + length].iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte))
}

fn read(disk: &mut Blocks, at: u64, length: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; length];
    disk.seek(SeekFrom::Start(at))?;
    disk.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn write(disk: &mut Blocks, at: u64, bytes: &[u8]) -> Result<()> {
    disk.seek(SeekFrom::Start(at))?;
    disk.write_all(bytes)?;
    Ok(())
}

impl Saved {
    /// The copies in a partition, if there are any. The header is sealed with a checksum, and is this file
    /// system's by its identifier.
    pub fn find(mut disk: Blocks, start: u64, partition: u64) -> Result<Option<Saved>> {
        let uuid = read(&mut disk, start + SUPERBLOCK, 1024)?[104..120].to_vec();
        let whole = partition / STEP;
        let mut newest: Option<(u64, u64, u64, u64, Vec<(u64, u64)>)> = None;
        for place in 1..=PLACES.min(whole.saturating_sub(1)) {
            let at = (whole - place) * STEP;
            let first = read(&mut disk, start + at, SECTOR)?;
            if &first[..16] != b"HELOX-EXT4-SAVED" || number(&first, 16, 4) != 1 || first[24..40] != uuid[..] {
                continue;
            }
            let header = read(&mut disk, start + at, HEADER)?;
            if number(&header, HEADER - 4, 4) != u64::from(crc32c(&header[..HEADER - 4])) {
                continue;
            }
            let (block, nonce, count) = (number(&header, 20, 4), number(&header, 56, 8), number(&header, 64, 4) as usize);
            if newest.as_ref().is_some_and(|other| other.3 >= nonce) {
                continue;
            }
            let stretches: Vec<_> = (0..count.min((HEADER - 80) / 16)).map(|n| (number(&header, 72 + n * 16, 8), number(&header, 80 + n * 16, 8))).collect();
            let old_size = number(&header, 40, 8) * block;
            if !(1024..=65536).contains(&block) || !block.is_power_of_two() || old_size > partition || stretches.iter().any(|(first, length)| (first + length) * block > partition) {
                continue;
            }
            newest = Some((at, block, old_size, nonce, stretches));
        }
        Ok(newest.map(|(at, block, old_size, nonce, stretches)| Saved { disk, start, at, block, old_size, nonce, stretches }))
    }

    /// Takes away what an earlier move left, so that only one is ever to be found.
    pub fn forget_all(path: &std::path::Path, start: u64, partition: u64) -> Result<()> {
        while let Some(mut saved) = Saved::find(Blocks::open(path, true)?, start, partition)? {
            write(&mut saved.disk, start + saved.at, &[0; SECTOR])?;
            saved.disk.flush()?;
        }
        Ok(())
    }

    /// Reads blocks of the room the copies are in, wherever its stretches are.
    fn room(&mut self, mut first: u64, count: u64) -> Result<Option<Vec<u8>>> {
        let mut bytes = Vec::new();
        let mut left = count;
        for (begin, length) in self.stretches.clone() {
            if first >= length {
                first -= length;
                continue;
            }
            let here = left.min(length - first);
            bytes.extend(read(&mut self.disk, self.start + (begin + first) * self.block, (here * self.block) as usize)?);
            left -= here;
            first = 0;
            if left == 0 {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
    }

    /// The next copied blocks, or nothing when the one there is not whole: what it is of was then not
    /// written over yet.
    fn record(&mut self, next: u64, sequence: u64) -> Result<Option<(Vec<u64>, Vec<u8>)>> {
        let Some(head) = self.room(next, 1)? else { return Ok(None) };
        let count = number(&head, 24, 4) as usize;
        if &head[..8] != b"HXRECORD" || number(&head, 8, 8) != self.nonce || number(&head, 16, 8) != sequence || count == 0 || count > CHUNK || number(&head, RECORD_CRC, 4) != u64::from(crc32c(&head[..RECORD_CRC])) {
            return Ok(None);
        }
        let Some(data) = self.room(next + 1, count as u64)? else { return Ok(None) };
        if number(&head, 28, 4) != u64::from(crc32c(&data)) {
            return Ok(None);
        }
        Ok(Some(((0..count).map(|n| number(&head, 32 + n * 8, 8)).collect(), data)))
    }

    fn set_magic(&mut self, magic: [u8; 2]) -> Result<()> {
        // One sector: it is written or it is not.
        let mut sector = read(&mut self.disk, self.start + SUPERBLOCK, SECTOR)?;
        sector[MAGIC_AT..MAGIC_AT + 2].copy_from_slice(&magic);
        self.disk.flush()?;
        write(&mut self.disk, self.start + SUPERBLOCK, &sector)?;
        self.disk.flush()?;
        Ok(())
    }

    /// Puts every block back as it was before the move began.
    pub fn roll_back(&mut self) -> Result<()> {
        let block = self.block;
        let with_superblock = SUPERBLOCK / block;
        self.set_magic(MASK)?;
        let (mut next, mut sequence, mut superblock) = (0, 0, None);
        while let Some((numbers, data)) = self.record(next, sequence)? {
            for (number, bytes) in numbers.iter().zip(data.chunks_exact(block as usize)) {
                ensure!(number * block < self.old_size, "a copy of a block that was not there");
                let mut bytes = bytes.to_vec();
                if *number == with_superblock {
                    // Masked still, until all the rest is back.
                    let at = (SUPERBLOCK % block) as usize + MAGIC_AT;
                    ensure!(bytes[at..at + 2] == MAGIC, "the copy of the superblock is not one");
                    bytes[at..at + 2].copy_from_slice(&MASK);
                    superblock = Some(());
                }
                write(&mut self.disk, self.start + number * block, &bytes)?;
            }
            next += 1 + numbers.len() as u64;
            sequence += 1;
        }
        superblock.context("the copy of the superblock is missing")?;
        self.set_magic(MAGIC)
    }

    /// The move went well: says so on the disk, and lets the file system be seen again.
    pub fn finish(&mut self) -> Result<()> {
        let mut superblock = read(&mut self.disk, self.start + SUPERBLOCK, 1024)?;
        superblock[MAGIC_AT..MAGIC_AT + 2].copy_from_slice(&MAGIC);
        let mut note = vec![0; NOTE];
        note[..16].copy_from_slice(b"HELOX-EXT4-ENDED");
        note[16..24].copy_from_slice(&self.nonce.to_le_bytes());
        // The superblock itself and not a checksum of it: it ends with its own, over which every checksum of
        // the kind comes out the same.
        note[SECTOR..SECTOR + 1024].copy_from_slice(&superblock);
        let sum = crc32c(&note[..24]);
        note[24..28].copy_from_slice(&sum.to_le_bytes());
        write(&mut self.disk, self.start + self.at + HEADER as u64, &note)?;
        self.set_magic(MAGIC)
    }

    /// Whether the file system is, to the byte of its superblock, what the move left: nobody has used it.
    pub fn untouched_since(&mut self) -> Result<bool> {
        let note = read(&mut self.disk, self.start + self.at + HEADER as u64, NOTE)?;
        let superblock = read(&mut self.disk, self.start + SUPERBLOCK, 1024)?;
        Ok(&note[..16] == b"HELOX-EXT4-ENDED"
            && number(&note, 16, 8) == self.nonce
            && number(&note, 24, 4) == u64::from(crc32c(&note[..24]))
            && note[SECTOR..SECTOR + 1024] == superblock[..])
    }
}
