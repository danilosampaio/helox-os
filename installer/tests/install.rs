//! The installer, run as it is run, against a disk made in a file: a partition table with an EFI partition
//! holding another system's loader, a partition of that other system full of its data, and free space.
//! What it must do, and what it must leave alone.

use std::collections::{hash_map::DefaultHasher, BTreeMap};
use std::fs::{self, File, OpenOptions};
use std::hash::Hasher;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use fscommon::StreamSlice;
use gpt::disk::LogicalBlockSize;
use gpt::partition::Partition;
use gpt::{partition_types, GptConfig};
use redoxfs::{DiskIo, FileSystem, Node, TreePtr};

const SECTOR: u64 = 512;
const MIB: u64 = 2048; // sectors
const DISK: u64 = 4 * 1024 * MIB; // 4 GiB, sparse
const EFI: (u64, u64) = (MIB, 64 * MIB);
const OTHER: (u64, u64) = (65 * MIB, 128 * MIB);
const FREE_FROM: u64 = 200 * MIB;
const FREE_SECTORS: u64 = 3 * 1024 * MIB + 64 * MIB;

struct Place(PathBuf);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(name: &str) -> Place {
    let at = std::env::temp_dir().join(format!("helox-install-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&at);
    fs::create_dir_all(&at).unwrap();
    Place(at)
}

/// The other system's data: a pattern no file system would write by chance.
fn pattern(sector: u64) -> [u8; 512] {
    let mut bytes = [0u8; 512];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = (sector.wrapping_mul(31) as usize + i * 7) as u8;
    }
    bytes
}

fn make_disk(path: &Path) {
    make_disk_of(path, DISK);
}

fn make_disk_of(path: &Path, sectors: u64) {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path).unwrap();
    file.set_len(sectors * SECTOR).unwrap();
    let mut file = file;
    gpt::mbr::ProtectiveMBR::with_lb_size(u32::try_from(sectors - 1).unwrap()).overwrite_lba0(&mut file).unwrap();
    let mut table = GptConfig::new().writable(true).initialized(false).logical_block_size(LogicalBlockSize::Lb512).create_from_device(Box::new(file), None).unwrap();
    let mut all = BTreeMap::new();
    all.insert(1, Partition { part_type_guid: partition_types::EFI, part_guid: uuid::Uuid::new_v4(), first_lba: EFI.0, last_lba: EFI.0 + EFI.1 - 1, flags: 0, name: "EFI System Partition".into() });
    all.insert(2, Partition { part_type_guid: partition_types::LINUX_FS, part_guid: uuid::Uuid::new_v4(), first_lba: OTHER.0, last_lba: OTHER.0 + OTHER.1 - 1, flags: 0, name: "other".into() });
    table.update_partitions(all).unwrap();
    table.write().unwrap();

    let mut file = OpenOptions::new().read(true).write(true).open(path).unwrap();
    {
        let slice = StreamSlice::new(&mut file, EFI.0 * SECTOR, (EFI.0 + EFI.1) * SECTOR).unwrap();
        fatfs::format_volume(slice, fatfs::FormatVolumeOptions::new()).unwrap();
    }
    {
        let slice = StreamSlice::new(&mut file, EFI.0 * SECTOR, (EFI.0 + EFI.1) * SECTOR).unwrap();
        let esp = fatfs::FileSystem::new(slice, fatfs::FsOptions::new()).unwrap();
        let fedora = esp.root_dir().create_dir("EFI").unwrap().create_dir("fedora").unwrap();
        fedora.create_file("shimx64.efi").unwrap().write_all(b"MZ the other system's loader").unwrap();
    }
    for sector in (OTHER.0..OTHER.0 + OTHER.1).step_by(97) {
        file.seek(SeekFrom::Start(sector * SECTOR)).unwrap();
        file.write_all(&pattern(sector)).unwrap();
    }
}

/// A small system to copy, as an image file: a few files, and the record an installed system keeps.
fn make_source(path: &Path) {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path).unwrap();
    file.set_len(64 * 1024 * 1024).unwrap();
    let mut fs = FileSystem::create(DiskIo(file), None, 1, 0).unwrap();
    let root = TreePtr::<Node>::root();
    fs.tx(|tx| {
        let usr = tx.create_node(root, "usr", Node::MODE_DIR | 0o755, 1, 0)?;
        let hello = tx.create_node(usr.ptr(), "hello", Node::MODE_FILE | 0o644, 1, 0)?;
        tx.write_node(hello.ptr(), 0, b"hello from the system that was copied", 1, 0)?;
        let var = tx.create_node(root, "var", Node::MODE_DIR | 0o755, 1, 0)?;
        let record = tx.create_node(var.ptr(), "helox-record", Node::MODE_FILE | 0o600, 1, 0)?;
        // As helox-logs.c lays it out: a map sector, then the text, then the archive.
        let mut map = b"HELOX-MAP-1 \nlog 1 1024\nmedia 3 2048\n".to_vec();
        map.resize(512, b'\n');
        tx.write_node(record.ptr(), 0, &map, 1, 0)?;
        tx.write_node(record.ptr(), 512, b"a line of the log\n", 1, 0)?;
        // The file has its whole length, as helox-logs.c makes it: the archive's last byte written.
        tx.write_node(record.ptr(), 3 * 512 + 2048 - 1, &[0], 1, 0)?;
        Ok(())
    })
    .unwrap();
}

/// A digest of a stretch of the disk, to tell whether it changed. Read a piece at a time: the disk is 4 GiB,
/// mostly holes, and whole copies of it in memory took more than a machine has.
fn digest(disk: &Path, first: u64, sectors: u64) -> u64 {
    let mut file = File::open(disk).unwrap();
    file.seek(SeekFrom::Start(first * SECTOR)).unwrap();
    let mut left = (sectors * SECTOR) as usize;
    let mut piece = vec![0u8; 1 << 20];
    let mut hasher = DefaultHasher::new();
    while left > 0 {
        let length = left.min(piece.len());
        file.read_exact(&mut piece[..length]).unwrap();
        hasher.write(&piece[..length]);
        left -= length;
    }
    hasher.finish()
}

fn installer(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_helox-install")).args(args).output().unwrap()
}

#[test]
fn installs_beside_another_system_and_touches_nothing_else() {
    let at = place("beside");
    let (disk, source, loader) = (at.0.join("disk.img"), at.0.join("source.img"), at.0.join("loader.efi"));
    make_disk(&disk);
    make_source(&source);
    fs::write(&loader, b"MZ helox's loader").unwrap();
    // The other system's partition, what lies between the partitions, and the disk after the new one.
    let tail = FREE_FROM + FREE_SECTORS;
    let others = [(OTHER.0, OTHER.1), (EFI.0 + EFI.1, OTHER.0 - EFI.0 - EFI.1), (OTHER.0 + OTHER.1, FREE_FROM - OTHER.0 - OTHER.1), (tail, DISK - 34 - tail)];
    let seen = || others.map(|(first, sectors)| digest(&disk, first, sectors));
    let before = seen();

    let free = format!("{FREE_FROM}:{FREE_SECTORS}");
    let out = installer(&["install", "--disk", disk.to_str().unwrap(), "--free", &free, "--source", source.to_str().unwrap(), "--loader", loader.to_str().unwrap()]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
    assert!(said.lines().any(|line| line == "done"), "{said}");

    // The table has one partition more, named Helox, where it was asked.
    let table = GptConfig::new().writable(false).logical_block_size(LogicalBlockSize::Lb512).open(&disk).unwrap();
    let helox: Vec<_> = table.partitions().values().filter(|p| p.name == "Helox").collect();
    assert_eq!(helox.len(), 1);
    assert_eq!((helox[0].first_lba, helox[0].last_lba), (FREE_FROM, FREE_FROM + FREE_SECTORS - 1));
    assert_eq!(table.partitions().len(), 3);

    // The other system's partition, and every byte between the partitions, are as they were.
    assert_eq!(seen(), before, "the other system's partition, or the room around the partitions, changed");

    // The EFI partition holds the other system's loader as it was, and Helox's beside it.
    let mut file = File::open(&disk).unwrap();
    let esp = fatfs::FileSystem::new(StreamSlice::new(&mut file, EFI.0 * SECTOR, (EFI.0 + EFI.1) * SECTOR).unwrap(), fatfs::FsOptions::new()).unwrap();
    let mut theirs = Vec::new();
    esp.root_dir().open_file("EFI/fedora/shimx64.efi").unwrap().read_to_end(&mut theirs).unwrap();
    assert_eq!(theirs, b"MZ the other system's loader");
    let mut ours = Vec::new();
    esp.root_dir().open_file("EFI/helox/bootx64.efi").unwrap().read_to_end(&mut ours).unwrap();
    assert_eq!(ours, b"MZ helox's loader");
    drop(esp);

    // The new partition holds the system that was copied.
    let part = StreamSlice::new(File::open(&disk).unwrap(), FREE_FROM * SECTOR, (FREE_FROM + FREE_SECTORS) * SECTOR).unwrap();
    let mut system = FileSystem::open(DiskIo(part), None, None, false).unwrap();
    let hello = system.tx(|tx| {
        let usr = tx.find_node(TreePtr::root(), "usr")?;
        tx.find_node(usr.ptr(), "hello")
    });
    let mut bytes = vec![0u8; 64];
    let got = system.tx(|tx| tx.read_node(hello.unwrap().ptr(), 0, &mut bytes, 0, 0)).unwrap();
    assert_eq!(&bytes[..got], b"hello from the system that was copied");
    drop(system);

    // And its record can be read back from another system, without the disk being written to.
    let disk_before_record = digest(&disk, 0, DISK);
    let to = at.0.join("record");
    let out = installer(&["record", "--disk", disk.to_str().unwrap(), "--to", to.to_str().unwrap()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(fs::read(to.join("helox.log")).unwrap().starts_with(b"a line of the log\n"));
    assert_eq!(fs::read(to.join("media.tar")).unwrap().len(), 2048);
    assert_eq!(digest(&disk, 0, DISK), disk_before_record, "reading the record wrote to the disk");
}

/// A boot entry as another system's tools write them: here for the file named, in the partition named.
fn entry(name: &str, before: &[u8], partition: &[u8], file: &str) -> Vec<u8> {
    let letters = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let mut path = before.to_vec();
    path.extend_from_slice(partition);
    path.extend_from_slice(&[4, 4]);
    path.extend_from_slice(&(4 + letters(file).len() as u16).to_le_bytes());
    path.extend_from_slice(&letters(file));
    path.extend_from_slice(&[0x7f, 0xff, 4, 0]);
    let mut bytes = vec![7, 0, 0, 0, 1, 0, 0, 0]; // the variable's attributes, the entry's
    bytes.extend_from_slice(&(path.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&letters(name));
    bytes.extend_from_slice(&path);
    bytes
}

#[test]
fn the_firmware_is_told_of_it_after_the_other_system_and_once() {
    const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
    let at = place("entry");
    let (disk, source, loader, vars) = (at.0.join("disk.img"), at.0.join("source.img"), at.0.join("loader.efi"), at.0.join("vars"));
    make_disk(&disk);
    make_source(&source);
    fs::write(&loader, b"MZ helox's loader").unwrap();
    fs::create_dir(&vars).unwrap();
    let variable = |name: &str| vars.join(format!("{name}-{GLOBAL}"));

    let table = GptConfig::new().writable(false).logical_block_size(LogicalBlockSize::Lb512).open(&disk).unwrap();
    let mut partition = vec![4, 1, 42, 0, 1, 0, 0, 0];
    partition.extend_from_slice(&EFI.0.to_le_bytes());
    partition.extend_from_slice(&EFI.1.to_le_bytes());
    partition.extend_from_slice(&table.partitions()[&1].part_guid.to_bytes_le());
    partition.extend_from_slice(&[2, 2]);
    let fedora = entry("Fedora", &[], &partition, "\\EFI\\fedora\\shimx64.efi");
    fs::write(variable("Boot0000"), &fedora).unwrap();
    fs::write(variable("BootOrder"), [7, 0, 0, 0, 0, 0, 2, 0]).unwrap(); // 0000, and 0002 that is no more

    let free = format!("{FREE_FROM}:{FREE_SECTORS}");
    let install = |place: &[&str]| {
        let mut args = vec!["install", "--disk", disk.to_str().unwrap(), "--source", source.to_str().unwrap(), "--loader", loader.to_str().unwrap(), "--variables", vars.to_str().unwrap()];
        args.extend_from_slice(place);
        let out = installer(&args);
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{said}");
        assert!(said.lines().any(|line| line == "done"), "{said}");
        said
    };
    let said = install(&["--free", &free]);
    assert!(said.contains("\nentry Boot0001\nnext\n"), "{said}");
    let ours = entry("Helox", &[], &partition, "\\EFI\\helox\\bootx64.efi");
    assert_eq!(fs::read(variable("Boot0001")).unwrap(), ours);
    // Last in the order, which is otherwise as it was; first at the next start and that one only.
    assert_eq!(fs::read(variable("BootOrder")).unwrap(), [7, 0, 0, 0, 0, 0, 2, 0, 1, 0]);
    assert_eq!(fs::read(variable("BootNext")).unwrap(), [7, 0, 0, 0, 1, 0]);
    assert_eq!(fs::read(variable("Boot0000")).unwrap(), fedora);

    // Installed again over itself: the entry there is stays the only one. So does one that begins with the
    // disk and how it is connected, as the boot loader writes it.
    assert!(install(&["--partition", "3"]).contains("\nentry Boot0001\n"));
    fs::write(variable("Boot0001"), entry("Helox", &[2, 1, 12, 0, 0xd0, 0x41, 3, 10, 0, 0, 0, 0], &partition, "\\EFI\\helox\\bootx64.efi")).unwrap();
    assert!(install(&["--partition", "3"]).contains("\nentry Boot0001\n"));
    assert_eq!(fs::read_dir(&vars).unwrap().count(), 4);
    assert_eq!(fs::read(variable("BootOrder")).unwrap(), [7, 0, 0, 0, 0, 0, 2, 0, 1, 0]);

    // A firmware that takes nothing: the installation is done all the same, and says so.
    fs::remove_dir_all(&vars).unwrap();
    assert!(install(&["--partition", "3"]).contains("\nno-entry "));
}

/// Two on one disk, the first put there by an installer that knew of one only: the second gets a folder, an
/// entry and a partition name of its own, and nothing of the first changes.
#[test]
fn a_second_one_leaves_the_first_as_it_is() {
    const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
    let at = place("second");
    let (disk, source, loader, vars) = (at.0.join("disk.img"), at.0.join("source.img"), at.0.join("loader.efi"), at.0.join("vars"));
    make_disk_of(&disk, 2 * DISK);
    make_source(&source);
    fs::create_dir(&vars).unwrap();

    let install = |place: &[&str], bytes: &[u8]| {
        fs::write(&loader, bytes).unwrap();
        let mut args = vec!["install", "--disk", disk.to_str().unwrap(), "--source", source.to_str().unwrap(), "--loader", loader.to_str().unwrap(), "--variables", vars.to_str().unwrap()];
        args.extend_from_slice(place);
        let out = installer(&args);
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{said}");
        said
    };
    let esp = || {
        let file = OpenOptions::new().read(true).write(true).open(&disk).unwrap();
        fatfs::FileSystem::new(StreamSlice::new(file, EFI.0 * SECTOR, (EFI.0 + EFI.1) * SECTOR).unwrap(), fatfs::FsOptions::new()).unwrap()
    };
    let in_esp = |path: &str| {
        let mut bytes = Vec::new();
        esp().root_dir().open_file(path).ok()?.read_to_end(&mut bytes).unwrap();
        Some(bytes)
    };
    let partitions = || GptConfig::new().writable(false).logical_block_size(LogicalBlockSize::Lb512).open(&disk).unwrap().partitions().clone();

    // The first, above the room left for the second; then without the file that the older installer did not write.
    let said = install(&["--free", &format!("{}:{FREE_SECTORS}", FREE_FROM + FREE_SECTORS)], b"MZ the first");
    assert!(said.contains("name Helox\n") && said.contains("\nentry Boot0000\n"), "{said}");
    assert_eq!(in_esp("EFI/helox/partition").unwrap(), format!("{}\n", partitions()[&3].part_guid).as_bytes());
    esp().root_dir().remove("EFI/helox/partition").unwrap();
    let first = digest(&disk, FREE_FROM + FREE_SECTORS, FREE_SECTORS);

    let said = install(&["--free", &format!("{FREE_FROM}:{FREE_SECTORS}")], b"MZ the second");
    assert!(said.contains("name Helox 2\n") && said.contains("\nentry Boot0001\nnext\n"), "{said}");
    let now = partitions();
    assert_eq!((now[&3].name.as_str(), now[&4].name.as_str()), ("Helox", "Helox 2"));
    assert_eq!(in_esp("EFI/helox/bootx64.efi").unwrap(), b"MZ the first");
    assert_eq!(in_esp("EFI/helox/partition"), None);
    assert_eq!(in_esp("EFI/helox-2/bootx64.efi").unwrap(), b"MZ the second");
    assert_eq!(in_esp("EFI/helox-2/partition").unwrap(), format!("{}\n", now[&4].part_guid).as_bytes());
    assert_eq!(digest(&disk, FREE_FROM + FREE_SECTORS, FREE_SECTORS), first, "the first Helox's partition changed");

    // Each installed again over itself keeps its own folder and entry, the first one too.
    assert!(install(&["--partition", "4"], b"MZ the second again").contains("name Helox 2\n"));
    assert_eq!(in_esp("EFI/helox/bootx64.efi").unwrap(), b"MZ the first");
    assert!(install(&["--partition", "3"], b"MZ the first again").contains("name Helox\n"));
    assert_eq!(in_esp("EFI/helox-2/bootx64.efi").unwrap(), b"MZ the second again");
    assert_eq!(fs::read(vars.join(format!("BootOrder-{GLOBAL}"))).unwrap(), [7, 0, 0, 0, 0, 0, 1, 0]);

    // The second one's partition deleted and made again: its folder is taken for the new one.
    assert!(installer(&["delete", "--disk", disk.to_str().unwrap(), "--partition", "4"]).status.success());
    assert!(install(&["--free", &format!("{FREE_FROM}:{FREE_SECTORS}")], b"MZ a third").contains("name Helox 2\n"));
    assert_eq!(in_esp("EFI/helox-2/partition").unwrap(), format!("{}\n", partitions()[&4].part_guid).as_bytes());
}

#[test]
fn refuses_what_would_harm_the_other_system() {
    let at = place("refuse");
    let (disk, source, loader) = (at.0.join("disk.img"), at.0.join("source.img"), at.0.join("loader.efi"));
    make_disk(&disk);
    make_source(&source);
    fs::write(&loader, b"MZ helox's loader").unwrap();
    let before = digest(&disk, 0, DISK);
    let (d, s, l) = (disk.to_str().unwrap(), source.to_str().unwrap(), loader.to_str().unwrap());
    let cases: [(&[&str], &str); 6] = [
        (&["--free", &format!("{}:{}", OTHER.0, FREE_SECTORS)], "over another partition"),
        (&["--free", &format!("{}:{}", FREE_FROM + 1, FREE_SECTORS)], "not on a megabyte"),
        (&["--free", &format!("{FREE_FROM}:{}", 1024 * MIB)], "too small"),
        (&["--partition", "1"], "the EFI partition"),
        (&["--partition", "9"], "no such partition"),
        (&["--free", &format!("{FREE_FROM}:{FREE_SECTORS}"), "--partition", "2"], "both places"),
    ];
    for (place_args, why) in cases {
        let mut args = vec!["install", "--disk", d, "--source", s, "--loader", l];
        args.extend_from_slice(place_args);
        let out = installer(&args);
        assert!(!out.status.success(), "went ahead {why}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("error:"), "said no error {why}");
    }
    // A loader the firmware could not start, and a dry run: nothing written either.
    fs::write(&loader, b"not a program").unwrap();
    let free = format!("{FREE_FROM}:{FREE_SECTORS}");
    assert!(!installer(&["install", "--disk", d, "--free", &free, "--source", s, "--loader", l]).status.success());
    fs::write(&loader, b"MZ helox's loader").unwrap();
    let out = installer(&["install", "--disk", d, "--free", &free, "--source", s, "--loader", l, "--dry-run"]);
    assert!(out.status.success());
    assert_eq!(digest(&disk, 0, DISK), before, "a refusal or a dry run wrote to the disk");
}
