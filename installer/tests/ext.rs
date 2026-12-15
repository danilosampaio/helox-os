//! Another system's ext4 made smaller and larger again by the installer, judged by this machine's own e2fsck
//! and debugfs. The tools the installer starts are the image's (tests/e2fs-tools.sh builds them here).
//! What a running Linux makes of such a file system, and how it takes it back, is in vmtest/ext4-linux.sh.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use serde_json::Value;

const MIB: u64 = 1 << 20;
const THEIRS: (u64, u64) = (65, 6 * 1024);
const AFTER: (u64, u64) = (65 + 6 * 1024, 64);
const DISK: u64 = 65 + 6 * 1024 + 64 + 128;

struct Place(PathBuf);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) -> Output {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    out
}

fn tools() -> &'static str {
    static TOOLS: OnceLock<String> = OnceLock::new();
    TOOLS.get_or_init(|| {
        let out = run(&mut Command::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/e2fs-tools.sh")));
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    })
}

fn place(name: &str) -> Place {
    let at = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ext-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&at);
    fs::create_dir_all(&at).unwrap();
    Place(at)
}

fn take(from: &Path, to: &Path, skip: u64, length: u64) {
    run(Command::new("dd").arg(format!("if={}", from.display())).arg(format!("of={}", to.display())).args(["bs=1M", "conv=sparse", &format!("skip={}", skip / MIB), &format!("count={}", length / MIB)]));
    OpenOptions::new().write(true).open(to).unwrap().set_len(length).unwrap();
}

/// A disk with an EFI partition, an ext4 whose files lie at its end (what was before them is deleted), and one
/// more partition after it, full.
fn make_disk(at: &Path) -> PathBuf {
    let (disk, theirs, files) = (at.join("disk.img"), at.join("theirs.img"), at.join("files"));
    fs::create_dir_all(files.join("home")).unwrap();
    for n in 0..300u32 {
        let content: Vec<u8> = (0..n * 131).map(|i| (i ^ n) as u8).collect();
        fs::write(files.join(format!("home/file{n}")), content).unwrap();
    }
    File::create(&theirs).unwrap().set_len(THEIRS.1 * MIB).unwrap();
    run(Command::new("mkfs.ext4").args(["-q", "-L", "linux"]).arg(&theirs));
    let filler = at.join("filler");
    File::create(&filler).unwrap().set_len(5 * 1024 * MIB).unwrap();
    // Given its blocks whole and not written to: five gigabytes that take no room here.
    let mut script = format!("write /dev/null filler\nfallocate filler 0 {}\nmkdir home\n", 5 * 256 * 1024 - 1);
    for n in 0..300 {
        script += &format!("write {} home/file{n}\n", files.join(format!("home/file{n}")).display());
    }
    script += "rm filler\n";
    fs::write(at.join("script"), script).unwrap();
    run(Command::new("debugfs").arg("-w").arg("-f").arg(at.join("script")).arg(&theirs));
    assert!(Command::new("e2fsck").args(["-f", "-y"]).arg(&theirs).output().unwrap().status.code().unwrap() <= 1);

    File::create(&disk).unwrap().set_len(DISK * MIB).unwrap();
    let mut table = Command::new("sfdisk").arg("-q").arg(&disk).stdin(std::process::Stdio::piped()).spawn().unwrap();
    let line = |(first, length): (u64, u64), kind: &str, name: &str| format!("start={},size={},type={kind},name=\"{name}\"\n", first * 2048, length * 2048);
    table.stdin.take().unwrap().write_all(format!("label: gpt\n{}{}{}", line((1, 64), "uefi", "EFI"), line(THEIRS, "linux", "linux"), line(AFTER, "linux", "after")).as_bytes()).unwrap();
    assert!(table.wait().unwrap().success());
    run(Command::new("dd").arg(format!("if={}", theirs.display())).arg(format!("of={}", disk.display())).args(["bs=1M", "conv=notrunc,sparse", &format!("seek={}", THEIRS.0)]));
    let mut file = OpenOptions::new().write(true).open(&disk).unwrap();
    file.seek(SeekFrom::Start(AFTER.0 * MIB)).unwrap();
    file.write_all(&vec![0xA5; (AFTER.1 * MIB) as usize]).unwrap();
    disk
}

fn installer(args: &[&str], disk: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_helox-install")).arg(args[0]).args(["--disk", disk.to_str().unwrap()]).args(&args[1..]).env("HELOX_E2FS", tools()).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
}

fn resize(disk: &Path, sectors: u64) -> (bool, String) {
    installer(&["resize", "--partition", "2", "--sectors", &sectors.to_string()], disk)
}

fn look(disk: &Path) -> Value {
    serde_json::from_str(&installer(&["look", "--partition", "2"], disk).1).unwrap()
}

fn length_of(disk: &Path, number: usize) -> (u64, u64) {
    let said: Value = serde_json::from_slice(&run(Command::new("sfdisk").arg("--json").arg(disk)).stdout).unwrap();
    let one = &said["partitiontable"]["partitions"][number - 1];
    (one["start"].as_u64().unwrap(), one["size"].as_u64().unwrap())
}

/// Sound, no longer than its partition, every file as it was, and the partition after it untouched.
fn judge(at: &Path, disk: &Path, when: &str) {
    let (first, sectors) = length_of(disk, 2);
    let out = at.join("judged.img");
    let _ = fs::remove_file(&out);
    take(disk, &out, first * 512, sectors * 512);
    let check = Command::new("e2fsck").args(["-f", "-n"]).arg(&out).output().unwrap();
    assert!(check.status.success(), "{when}: {}", String::from_utf8_lossy(&check.stdout));
    let head = String::from_utf8(run(Command::new("dumpe2fs").arg("-h").arg(&out)).stdout).unwrap();
    let number = |name: &str| -> u64 { head.lines().find_map(|line| line.strip_prefix(name)).unwrap().trim().parse().unwrap() };
    assert!(number("Block count:") * number("Block size:") <= sectors * 512, "{when}: longer than its partition");
    let back = at.join("back");
    let _ = fs::remove_dir_all(&back);
    fs::create_dir_all(&back).unwrap();
    run(Command::new("debugfs").args(["-R", &format!("rdump /home {}", back.display())]).arg(&out));
    run(Command::new("diff").arg("-r").arg(at.join("files/home")).arg(back.join("home")));
    let mut after = vec![0u8; (AFTER.1 * MIB) as usize];
    let mut file = File::open(disk).unwrap();
    file.seek(SeekFrom::Start(AFTER.0 * MIB)).unwrap();
    file.read_exact(&mut after).unwrap();
    assert!(after.iter().all(|byte| *byte == 0xA5), "{when}: the partition after it changed");
    assert_eq!(fs::metadata(disk).unwrap().len(), DISK * MIB, "{when}: the disk was cut");
}

#[test]
fn an_ext4_is_made_smaller_and_large_again_with_its_files_moved() {
    let at = place("smaller");
    let disk = make_disk(&at.0);
    let before = fs::metadata(&disk).unwrap().modified().unwrap();
    let said = look(&disk);
    let least = said["least"].as_u64().unwrap();
    assert_eq!((said["bytes"].as_u64(), said["moves"].as_bool()), (Some(THEIRS.1 * MIB), Some(true)), "{said}");
    assert!(least % MIB == 0 && least > 2 << 30 && least < 3 << 30, "{said}");
    assert_eq!(fs::metadata(&disk).unwrap().modified().unwrap(), before, "looking wrote to the disk");

    // Files lie beyond where it will end: they have to be moved.
    let at_block = String::from_utf8(run(Command::new("debugfs").args(["-R", "blocks /home/file299"]).arg(at.0.join("theirs.img"))).stdout).unwrap();
    assert!(at_block.split_whitespace().next().unwrap().parse::<u64>().unwrap() * 4096 > least, "{at_block}");
    let (ok, told) = resize(&disk, least / 512);
    assert!(ok && told.ends_with("done\n"), "{told}");
    assert_eq!(length_of(&disk, 2), (THEIRS.0 * 2048, least / 512));
    judge(&at.0, &disk, "made smaller");

    assert!(!resize(&disk, least / 512 - 2 * 1024 * 2048).0, "below the least");
    assert!(!resize(&disk, THEIRS.1 * 2048 + 2048).0, "over the next partition");
    // Used since, it is not taken back: that would undo what was done with it.
    let used = at.0.join("used.img");
    run(Command::new("cp").args(["--sparse=always"]).arg(&disk).arg(&used));
    run(Command::new("debugfs").args(["-w", "-R", "mkdir since"]).arg(format!("{}?offset={}", used.display(), THEIRS.0 * MIB)));
    let (ok, told) = resize(&used, THEIRS.1 * 2048);
    assert!(!ok && told.contains("used since"), "{told}");
    assert_eq!(length_of(&used, 2).1, least / 512);

    let (ok, told) = resize(&disk, THEIRS.1 * 2048);
    assert!(ok, "{told}");
    assert_eq!(length_of(&disk, 2).1, THEIRS.1 * 2048);
    judge(&at.0, &disk, "taken back");
    let back = at.0.join("back.img");
    take(&disk, &back, THEIRS.0 * MIB, THEIRS.1 * MIB);
    let all_of = |image: &Path| String::from_utf8_lossy(&run(Command::new("dumpe2fs").arg(image)).stdout).into_owned();
    assert_eq!(all_of(&back), all_of(&at.0.join("theirs.img")), "taken back, it is not what it was");
}

#[test]
fn one_that_is_not_sound_is_left_alone_until_it_is_mended() {
    let at = place("errors");
    let disk = make_disk(&at.0);
    let patch = |offset: u64, bytes: &[u8]| {
        let mut file = OpenOptions::new().write(true).open(&disk).unwrap();
        file.seek(SeekFrom::Start(THEIRS.0 * MIB + offset)).unwrap();
        file.write_all(bytes).unwrap();
    };
    let mut superblock = vec![0u8; 1024];
    let mut file = File::open(&disk).unwrap();
    file.seek(SeekFrom::Start(THEIRS.0 * MIB + 1024)).unwrap();
    file.read_exact(&mut superblock).unwrap();

    // Not shut down: the journal has something to take in.
    patch(1024 + 96, &[superblock[96] | 4]);
    assert_eq!(look(&disk)["refused"], "unclean");
    assert!(!resize(&disk, 4 * 1024 * 2048).0);
    patch(1024, &superblock);
    // What resize2fs leaves when it is stopped: the file system says it has errors.
    run(Command::new("debugfs").args(["-w", "-R", "ssv state 3"]).arg(format!("{}?offset={}", disk.display(), THEIRS.0 * MIB)));
    assert_eq!(look(&disk)["refused"], "errors");
    let (ok, told) = resize(&disk, 4 * 1024 * 2048);
    assert!(!ok && told.contains("error:"), "{told}");
    assert_eq!(length_of(&disk, 2).1, THEIRS.1 * 2048);

    let (ok, told) = installer(&["repair", "--partition", "2"], &disk);
    assert!(ok && told.ends_with("done\n"), "{told}");
    judge(&at.0, &disk, "mended");
    assert!(look(&disk)["least"].is_u64());
    assert!(!installer(&["repair", "--partition", "1"], &disk).0, "the EFI partition is not ext4");
}
