//! Making room for Helox: another system's btrfs partition made smaller and large again, a partition taken
//! out, and the power gone at every write of it. The file systems are real ones, made and judged by btrfs's
//! own tools; without them (`mkfs.btrfs`, `btrfs`) these tests say so and do nothing.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gpt::disk::LogicalBlockSize;
use gpt::partition::Partition;
use gpt::{partition_types, GptConfig};
use serde_json::Value;

const MIB: u64 = 1 << 20;
const EFI: (u64, u64) = (1, 64); // in megabytes: where it begins, how long it is
const THEIRS: (u64, u64) = (65, 6 * 1024);
const AFTER: (u64, u64) = (65 + 6 * 1024, 64);
const DISK: u64 = 65 + 6 * 1024 + 64 + 128;

struct Place(PathBuf);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(name: &str) -> Option<Place> {
    if Command::new("mkfs.btrfs").arg("--version").output().is_err() || Command::new("btrfs").arg("--version").output().is_err() {
        eprintln!("no btrfs tools here: nothing tried");
        return None;
    }
    // On a disk, not in memory: the images are large, if mostly holes.
    let at = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("room-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&at);
    fs::create_dir_all(&at).unwrap();
    Some(Place(at))
}

fn run(command: &mut Command) -> Output {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    out
}

/// A disk with an EFI partition, another system's btrfs with files in it, and one more partition after it.
fn make_disk(at: &Path, options: &[&str]) -> PathBuf {
    let (disk, theirs, files) = (at.join("disk.img"), at.join("theirs.img"), at.join("files"));
    fs::create_dir_all(files.join("home")).unwrap();
    for n in 0..300u32 {
        let content: Vec<u8> = (0..n * 131).map(|i| (i ^ n) as u8).collect();
        fs::write(files.join(format!("home/file{n}")), content).unwrap();
    }
    File::create(&theirs).unwrap().set_len(THEIRS.1 * MIB).unwrap();
    run(Command::new("mkfs.btrfs").args(["-q", "-L", "fedora", "--rootdir"]).arg(&files).args(options).arg(&theirs));

    let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&disk).unwrap();
    file.set_len(DISK * MIB).unwrap();
    let mut file = file;
    let sectors = |mib: u64| mib * 2048;
    gpt::mbr::ProtectiveMBR::with_lb_size(u32::try_from(sectors(DISK) - 1).unwrap()).overwrite_lba0(&mut file).unwrap();
    let mut table = GptConfig::new().writable(true).initialized(false).logical_block_size(LogicalBlockSize::Lb512).create_from_device(Box::new(file), None).unwrap();
    let mut all = BTreeMap::new();
    for (number, (first, length), kind, name) in [(1, EFI, partition_types::EFI, "EFI System Partition"), (2, THEIRS, partition_types::LINUX_FS, "fedora"), (3, AFTER, partition_types::LINUX_FS, "after")] {
        all.insert(number, Partition { part_type_guid: kind, part_guid: uuid::Uuid::new_v4(), first_lba: sectors(first), last_lba: sectors(first + length) - 1, flags: 0, name: name.into() });
    }
    table.update_partitions(all).unwrap();
    table.write().unwrap();
    run(Command::new("dd").arg(format!("if={}", theirs.display())).arg(format!("of={}", disk.display())).args(["bs=1M", "conv=notrunc,sparse", &format!("seek={}", THEIRS.0)]));
    let mut file = OpenOptions::new().write(true).open(&disk).unwrap();
    file.seek(SeekFrom::Start(AFTER.0 * MIB)).unwrap();
    file.write_all(&vec![0xA5; (AFTER.1 * MIB) as usize]).unwrap();
    disk
}

fn installer(args: &[&str], disk: &Path, cut: Option<(u32, bool)>) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_helox-install"));
    command.arg(args[0]).args(["--disk", disk.to_str().unwrap()]).args(&args[1..]);
    if let Some((at, half)) = cut {
        command.env("HELOX_CUT_AT", at.to_string());
        if half {
            command.env("HELOX_CUT_HALF", "1");
        }
    }
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
}

fn look(disk: &Path) -> Value {
    serde_json::from_str(&installer(&["look", "--partition", "2"], disk, None).1).unwrap()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    first_lba: u64,
    last_lba: u64,
    guid: String,
    kind: String,
    name: String,
}

/// The partitions as Linux's own tool sees them, by their numbers: it too takes the second copy of the
/// table when the first is not sound.
fn partitions(disk: &Path) -> BTreeMap<u32, Seen> {
    let out = Command::new("sfdisk").arg("--json").arg(disk).output().unwrap();
    let said: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("no partition table: {}", String::from_utf8_lossy(&out.stderr)));
    let node = disk.to_str().unwrap();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    said["partitiontable"]["partitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| {
            let number = one["node"].as_str().unwrap()[node.len()..].trim_start_matches('p').parse().unwrap();
            let (first, size) = (one["start"].as_u64().unwrap(), one["size"].as_u64().unwrap());
            (number, Seen { first_lba: first, last_lba: first + size - 1, guid: text(&one["uuid"]), kind: text(&one["type"]), name: text(&one["name"]) })
        })
        .collect()
}

/// What btrfs's own tool says of the file system in partition 2, taken out of the disk as the partition has
/// it: sound, every file as it was, and sizes that Linux mounts (the superblock's not below the device's,
/// and that one not beyond the partition).
fn judge(at: &Path, disk: &Path, when: &str) -> u64 {
    let their = &partitions(disk)[&2];
    let (first, length) = (their.first_lba * 512, (their.last_lba - their.first_lba + 1) * 512);
    let out = at.join("judged.img");
    let _ = fs::remove_file(&out);
    run(Command::new("dd").arg(format!("if={}", disk.display())).arg(format!("of={}", out.display())).args(["bs=1M", "conv=sparse", "iflag=skip_bytes,count_bytes", &format!("skip={first}"), &format!("count={length}")]));
    OpenOptions::new().write(true).open(&out).unwrap().set_len(length).unwrap();
    let check = Command::new("btrfs").args(["check", "--check-data-csum"]).arg(&out).output().unwrap();
    let said = String::from_utf8_lossy(&check.stdout).into_owned() + &String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success() && said.contains("no error found"), "{when}: {said}");

    let number = |text: &str, name: &str| -> u64 { text.lines().find_map(|line| line.trim().strip_prefix(name)).unwrap_or_else(|| panic!("{when}: no {name} in {text}")).split_whitespace().next().unwrap().parse().unwrap() };
    let head = String::from_utf8(run(Command::new("btrfs").args(["inspect-internal", "dump-super"]).arg(&out)).stdout).unwrap();
    let chunks = String::from_utf8(run(Command::new("btrfs").args(["inspect-internal", "dump-tree", "-t", "chunk"]).arg(&out)).stdout).unwrap();
    let superblock = number(&head, "total_bytes");
    let device: u64 = chunks.lines().find_map(|line| line.trim().strip_prefix("devid 1 total_bytes ")).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    assert!(superblock >= device && device <= length, "{when}: the superblock says {superblock}, the device's item {device}, the partition has {length}: Linux would not mount it");

    let back = at.join("restored");
    let _ = fs::remove_dir_all(&back);
    fs::create_dir_all(&back).unwrap();
    run(Command::new("btrfs").arg("restore").arg(&out).arg(&back));
    run(Command::new("diff").arg("-r").arg(at.join("files")).arg(&back));
    device
}

fn copy(from: &Path, to: &Path) {
    run(Command::new("cp").args(["--sparse=always", "--reflink=auto"]).arg(from).arg(to));
}

fn same(a: &Path, b: &Path) -> bool {
    Command::new("cmp").arg("-s").arg(a).arg(b).status().unwrap().success()
}

#[test]
fn a_btrfs_is_made_smaller_and_large_again_and_nothing_else_changes() {
    let Some(at) = place("smaller") else { return };
    let disk = make_disk(&at.0, &[]);
    let original = at.0.join("original.img");
    copy(&disk, &original);
    let before = partitions(&disk);

    let said = look(&disk);
    let least = said["least"].as_u64().unwrap();
    assert_eq!(said["bytes"], THEIRS.1 * MIB);
    assert!(least % MIB == 0 && least < 5 << 30 && least > 2 << 30, "{said}");
    assert!(same(&disk, &original), "looking wrote to the disk");

    // As small as it goes.
    let (ok, told) = installer(&["resize", "--partition", "2", "--sectors", &(least / 512).to_string()], &disk, None);
    assert!(ok && told.ends_with("done\n"), "{told}");
    assert_eq!(judge(&at.0, &disk, "made smaller"), least);
    let after = partitions(&disk);
    assert_eq!((after[&2].first_lba, after[&2].last_lba), (before[&2].first_lba, before[&2].first_lba + least / 512 - 1));
    assert_eq!((&after[&2].guid, &after[&2].kind, &after[&2].name), (&before[&2].guid, &before[&2].kind, &before[&2].name));
    assert_eq!((&after[&1], &after[&3]), (&before[&1], &before[&3]));
    // The space is told of as free, and as enough for Helox.
    let list: Value = serde_json::from_str(&String::from_utf8(Command::new(env!("CARGO_BIN_EXE_helox-install")).arg("list").arg(&disk).output().unwrap().stdout).unwrap()).unwrap();
    let free = &list["disks"][0]["free"][0];
    assert_eq!(free["first"], before[&2].first_lba + least / 512);

    // No smaller than that, and not over the partition that follows.
    for (sectors, why) in [(least / 512 - 2048, "below the least"), (THEIRS.1 * 2048 + 2048, "over the next partition"), (least / 512 + 1, "not on a megabyte")] {
        let (ok, told) = installer(&["resize", "--partition", "2", "--sectors", &sectors.to_string()], &disk, None);
        // One sector more is larger than now: allowed, and that is how it goes back to any size it had.
        assert_eq!(ok, why == "not on a megabyte", "{why}: {told}");
    }

    // And back: the disk is, byte for byte, what it was.
    let (ok, told) = installer(&["resize", "--partition", "2", "--sectors", &(THEIRS.1 * 2048).to_string()], &disk, None);
    assert!(ok, "{told}");
    assert!(same(&disk, &original), "made large again, the disk is not what it was");
}

#[test]
fn the_power_may_go_at_any_write() {
    let Some(at) = place("power") else { return };
    let disk = make_disk(&at.0, &[]);
    let least = look(&disk)["least"].as_u64().unwrap();
    let small = at.0.join("small.img");
    copy(&disk, &small);
    assert!(installer(&["resize", "--partition", "2", "--sectors", &(least / 512).to_string()], &small, None).0);

    let tried = at.0.join("tried.img");
    for (from, sectors, way) in [(&disk, least / 512, "smaller"), (&small, THEIRS.1 * 2048, "larger")] {
        let mut cuts = 0;
        for at_write in 0.. {
            copy(from, &tried);
            let resize = ["resize", "--partition", "2", "--sectors", &sectors.to_string()];
            if installer(&resize, &tried, Some((at_write, false))).0 {
                break;
            }
            cuts += 1;
            judge(&at.0, &tried, &format!("{way}, cut before write {at_write}"));
            // Asked again, it gets there.
            let (ok, told) = installer(&resize, &tried, None);
            assert!(ok, "{way}, after a cut before write {at_write}: {told}");
            judge(&at.0, &tried, &format!("{way}, finished after a cut before write {at_write}"));
        }
        assert!(cuts >= 4, "{way}: {cuts} cuts only");
        // The first two writes of the smaller way are the two copies of the device's item: cut in half,
        // each leaves the other to be read.
        if way == "smaller" {
            for at_write in 0..2 {
                copy(from, &tried);
                assert!(!installer(&["resize", "--partition", "2", "--sectors", &sectors.to_string()], &tried, Some((at_write, true))).0);
                judge(&at.0, &tried, &format!("write {at_write} cut in half"));
            }
        }
    }
}

#[test]
fn what_is_not_understood_is_left_alone() {
    let Some(at) = place("refused") else { return };
    let disk = make_disk(&at.0, &[]);
    let tried = at.0.join("tried.img");
    let patch = |offset: u64, bytes: &[u8]| {
        copy(&disk, &tried);
        let mut file = OpenOptions::new().read(true).write(true).open(&tried).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(bytes).unwrap();
    };
    let refused = |why: &str| {
        let before = at.0.join("before.img");
        copy(&tried, &before);
        assert_eq!(look(&tried)["refused"], why);
        let (ok, told) = installer(&["resize", "--partition", "2", "--sectors", &(5 * 1024 * 2048).to_string()], &tried, None);
        assert!(!ok && told.contains("error:"), "{why}: {told}");
        assert!(same(&tried, &before), "{why}: refused, and wrote to the disk all the same");
    };
    // A byte of the superblock changed; another system asleep on the disk; no file system at all.
    patch(THEIRS.0 * MIB + 65536 + 300, b"x");
    refused("damaged");
    patch(AFTER.0 * MIB + 4086, b"S1SUSPEND\0");
    refused("asleep");
    patch(THEIRS.0 * MIB + 65536, &[0; 4096]);
    refused("unknown");

    // Made with a single copy of its own records, or with another checksum.
    for (options, why) in [(["-m", "single"], "single"), (["--csum", "xxhash"], "unknown")] {
        let other = at.0.join(why);
        fs::create_dir_all(&other).unwrap();
        copy(&make_disk(&other, &options), &tried);
        refused(why);
    }
}

#[test]
fn a_partition_is_taken_out_and_only_that_one() {
    let Some(at) = place("delete") else { return };
    let disk = make_disk(&at.0, &[]);
    let before = partitions(&disk);
    assert!(!installer(&["delete", "--partition", "1"], &disk, None).0, "the EFI partition was taken out");
    assert!(!installer(&["delete", "--partition", "7"], &disk, None).0);
    assert_eq!(partitions(&disk), before);
    let (ok, told) = installer(&["delete", "--partition", "3"], &disk, None);
    assert!(ok, "{told}");
    let after = partitions(&disk);
    assert_eq!(after.len(), 2);
    assert_eq!((&after[&1], &after[&2]), (&before[&1], &before[&2]));
    let mut first = [0u8; 16];
    let mut file = File::open(&disk).unwrap();
    file.seek(SeekFrom::Start(AFTER.0 * MIB)).unwrap();
    file.read_exact(&mut first).unwrap();
    assert_eq!(first, [0xA5; 16], "what was in it was wiped");
    judge(&at.0, &disk, "with the partition after it gone");

    // One in the middle: the one after it keeps its number, which other systems may go by; and the number
    // set free is the one a new partition gets.
    let middle = at.0.join("middle.img");
    let disk = make_disk(&at.0, &[]);
    copy(&disk, &middle);
    let before = partitions(&middle);
    assert!(installer(&["delete", "--partition", "2"], &middle, None).0);
    let after = partitions(&middle);
    assert_eq!(after.keys().copied().collect::<Vec<_>>(), [1, 3]);
    assert_eq!((&after[&1], &after[&3]), (&before[&1], &before[&3]));

    // The power gone at each write of the table: it is the old one or the new one, never neither.
    for at_write in 0.. {
        copy(&disk, &middle);
        if installer(&["delete", "--partition", "2"], &middle, Some((at_write, false))).0 {
            assert!(at_write >= 4, "{at_write} writes only");
            break;
        }
        let there = partitions(&middle);
        assert!(there == before || there == after, "cut before write {at_write}: {there:?}");
        assert!(installer(&["delete", "--partition", "2"], &middle, None).0 || there == after);
        assert_eq!(partitions(&middle), after);
    }
}
