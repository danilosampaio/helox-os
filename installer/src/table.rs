//! The partition table of a disk (GPT), read and changed as little as can be: a partition stays in its
//! place of the table, which is its number, and what this program does not know of stays as it was.
//!
//! There are two copies of the table, at the two ends of the disk. The second is there for when the first is
//! not sound, but Linux does not take it by itself (its kernel wants the word `gpt` for that): the first
//! has to be sound at every moment, for the power may go at any. A copy is a list of entries and a header
//! with the list's checksum, which no disk writes both at once. So the new list is first written to a
//! place nobody uses, before the first partition; then the header, one sector, which a disk writes whole
//! or not at all, is made to point there; then the list's own place is written, and the header points
//! back to it.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{ensure, Context, Result};
use uuid::{uuid, Uuid};

use crate::blocks::Blocks;

const SECTOR: u64 = 512;
pub const EFI: Uuid = uuid!("C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
pub const LINUX: Uuid = uuid!("0FC63DAF-8483-4772-8E79-3D69D8477DE4");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    pub kind: Uuid,
    pub guid: Uuid,
    pub first: u64,
    pub last: u64,
    pub flags: u64,
    pub name: String,
}

impl Partition {
    pub fn sectors(&self) -> u64 {
        self.last - self.first + 1
    }
}

pub struct Table {
    /// The header of the first copy, as it is or as it should be.
    header: Vec<u8>,
    entries: Vec<u8>,
    /// Where the entries of the second copy are.
    second_entries: u64,
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 }))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn read(disk: &mut Blocks, sector: u64, bytes: usize) -> Result<Vec<u8>> {
    let mut read = vec![0; bytes];
    disk.seek(SeekFrom::Start(sector * SECTOR))?;
    disk.read_exact(&mut read)?;
    Ok(read)
}

fn write(disk: &mut Blocks, sector: u64, bytes: &[u8]) -> Result<()> {
    disk.seek(SeekFrom::Start(sector * SECTOR))?;
    disk.write_all(bytes)?;
    Ok(())
}

/// A copy of the table whose header is in that sector, when it is sound.
fn copy_at(disk: &mut Blocks, sector: u64) -> Option<(Vec<u8>, Vec<u8>)> {
    let header = read(disk, sector, SECTOR as usize).ok()?;
    let length = u32_at(&header, 12) as usize;
    if &header[..8] != b"EFI PART" || !(92..=SECTOR as usize).contains(&length) || u64_at(&header, 24) != sector {
        return None;
    }
    let mut unsealed = header[..length].to_vec();
    unsealed[16..20].fill(0);
    let (count, size) = (u32_at(&header, 80) as usize, u32_at(&header, 84) as usize);
    if crc32(&unsealed) != u32_at(&header, 16) || !(1..=1024).contains(&count) || size < 128 || size % 8 != 0 || size > 4096 {
        return None;
    }
    let entries = read(disk, u64_at(&header, 72), count * size).ok()?;
    (crc32(&entries) == u32_at(&header, 88)).then_some((header, entries))
}

impl Table {
    pub fn read(path: &Path) -> Result<Table> {
        let mut disk = Blocks::open(path, false)?;
        let last = (disk.size() / SECTOR).checked_sub(1).context("an empty disk")?;
        if let Some((header, entries)) = copy_at(&mut disk, 1) {
            let sectors = (entries.len() as u64).div_ceil(SECTOR);
            let second = u64_at(&header, 32);
            ensure!(second > u64_at(&header, 48) + sectors && second <= last, "the partition table does not fit the disk");
            let second_entries = copy_at(&mut disk, second).map_or(second - sectors, |(header, _)| u64_at(&header, 72));
            return Ok(Table { header, entries, second_entries });
        }
        // The first copy is not sound: the second is the table, and the first is to be what it should be.
        let (mut header, entries) = copy_at(&mut disk, last).context("no partition table of the GPT kind")?;
        let second_entries = u64_at(&header, 72);
        header[24..32].copy_from_slice(&1u64.to_le_bytes());
        header[32..40].copy_from_slice(&last.to_le_bytes());
        header[72..80].copy_from_slice(&2u64.to_le_bytes());
        Ok(Table { header, entries, second_entries })
    }

    fn entry_size(&self) -> usize {
        u32_at(&self.header, 84) as usize
    }

    /// The partitions, by their numbers.
    pub fn partitions(&self) -> BTreeMap<u32, Partition> {
        let id = |bytes: &[u8]| Uuid::from_bytes_le(bytes.try_into().unwrap());
        self.entries
            .chunks_exact(self.entry_size())
            .zip(1u32..)
            .filter(|(entry, _)| entry[..16] != [0; 16] && u64_at(entry, 40) >= u64_at(entry, 32))
            .map(|(entry, number)| {
                let name: Vec<u16> = entry[56..128].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|letter| *letter != 0).collect();
                (number, Partition { kind: id(&entry[..16]), guid: id(&entry[16..32]), first: u64_at(entry, 32), last: u64_at(entry, 40), flags: u64_at(entry, 48), name: String::from_utf16_lossy(&name) })
            })
            .collect()
    }

    /// The stretches that belong to no partition: where each begins, and how many sectors it has.
    pub fn free(&self) -> Vec<(u64, u64)> {
        let (mut from, last) = (u64_at(&self.header, 40), u64_at(&self.header, 48));
        let mut taken: Vec<(u64, u64)> = self.partitions().values().map(|partition| (partition.first, partition.last)).collect();
        taken.sort_unstable();
        let mut free = Vec::new();
        for (first, end) in taken {
            if first > from {
                free.push((from, first - from));
            }
            from = from.max(end + 1);
        }
        if last >= from {
            free.push((from, last - from + 1));
        }
        free
    }

    /// The last sector a partition may have.
    pub fn last_usable(&self) -> u64 {
        u64_at(&self.header, 48)
    }

    /// Puts a partition in a place of the table, or empties the place.
    pub fn set(&mut self, number: u32, partition: Option<&Partition>) -> Result<()> {
        let size = self.entry_size();
        let at = (number as usize).checked_sub(1).context("partitions are counted from 1")? * size;
        let entry = self.entries.get_mut(at..at + size).context("the partition table has no such place")?;
        let Some(partition) = partition else {
            entry.fill(0);
            return Ok(());
        };
        entry[..16].copy_from_slice(&partition.kind.to_bytes_le());
        entry[16..32].copy_from_slice(&partition.guid.to_bytes_le());
        entry[32..40].copy_from_slice(&partition.first.to_le_bytes());
        entry[40..48].copy_from_slice(&partition.last.to_le_bytes());
        entry[48..56].copy_from_slice(&partition.flags.to_le_bytes());
        let mut name: Vec<u8> = partition.name.encode_utf16().take(35).flat_map(u16::to_le_bytes).collect();
        name.resize(72, 0);
        entry[56..128].copy_from_slice(&name);
        Ok(())
    }

    /// A number no partition has.
    pub fn free_number(&self) -> Option<u32> {
        let there = self.partitions();
        (1..=(self.entries.len() / self.entry_size()) as u32).find(|number| !there.contains_key(number))
    }

    /// A place before every partition where the entries can lie for a moment.
    fn spare(&self) -> Option<u64> {
        let sectors = (self.entries.len() as u64).div_ceil(SECTOR);
        let own = u64_at(&self.header, 72);
        let first_partition = self.partitions().values().map(|partition| partition.first).min().unwrap_or(u64_at(&self.header, 40));
        let place = own + sectors;
        (own >= 2 && place + sectors <= first_partition).then_some(place)
    }

    /// Writes both copies, the second first, and reads the table back.
    pub fn write(&mut self, path: &Path) -> Result<()> {
        let (first, second) = (1, u64_at(&self.header, 32));
        let entries_sum = crc32(&self.entries);
        self.header[88..92].copy_from_slice(&entries_sum.to_le_bytes());
        let length = u32_at(&self.header, 12) as usize;
        let sealed = |own: u64, other: u64, entries: u64| {
            let mut header = self.header.clone();
            header[24..32].copy_from_slice(&own.to_le_bytes());
            header[32..40].copy_from_slice(&other.to_le_bytes());
            header[72..80].copy_from_slice(&entries.to_le_bytes());
            header[16..20].fill(0);
            let sum = crc32(&header[..length]);
            header[16..20].copy_from_slice(&sum.to_le_bytes());
            header
        };
        let first_entries = u64_at(&self.header, 72);
        let mut disk = Blocks::open(path, true)?;
        let mut lay_there = None;
        // Where there is no such place (a partition that begins right after the table, which no tool of
        // this century makes), the first copy is written as the second: the list and then its header.
        let spare = self.spare();
        let mut copies = vec![(second, first, self.second_entries)];
        copies.extend(spare.map(|spare| (first, second, spare)));
        copies.push((first, second, first_entries));
        if let Some(spare) = spare {
            lay_there = Some((spare, read(&mut disk, spare, self.entries.len())?));
        }
        for (own, other, entries) in copies {
            write(&mut disk, entries, &self.entries).context("the partition table could not be written")?;
            disk.flush()?;
            write(&mut disk, own, &sealed(own, other, entries)).context("the partition table could not be written")?;
            disk.flush()?;
            ensure!(copy_at(&mut disk, own).is_some_and(|(_, kept)| kept == self.entries), "the disk did not keep the new partition table");
        }
        // Nobody's place, but what lay there is put back.
        if let Some((spare, bytes)) = lay_there {
            write(&mut disk, spare, &bytes)?;
            disk.flush()?;
        }
        Ok(())
    }
}
