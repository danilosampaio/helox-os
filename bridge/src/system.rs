//! What the desktop may ask about the machine itself: how busy it is, what runs on it, and its network.

use std::fs;
use std::io;

use serde_json::{json, Value};

/// How many processes are told of at most: the ones holding the most memory.
const MOST: usize = 60;

/// Processor time since start (busy and in all, in the system's ticks, for whoever asks to take
/// differences), memory and the space of the system's disk in bytes, and, when asked for, the processes
/// that hold the most memory.
pub fn stats(with_processes: bool) -> io::Result<Value> {
    let (busy, total, cores) = processor()?;
    let (memory_total, memory_used) = memory()?;
    let (storage_total, storage_used) = space("/")?;
    let mut processes = if with_processes { processes() } else { Vec::new() };
    processes.sort_by_key(|process| std::cmp::Reverse(process["memory"].as_u64().unwrap_or(0)));
    processes.truncate(MOST);
    Ok(json!({
        "cpu": { "busy": busy, "total": total, "cores": cores },
        "memory": { "total": memory_total, "used": memory_used },
        "storage": { "total": storage_total, "used": storage_used },
        "processes": processes,
    }))
}

/// How much a file system holds and how much of that is taken, in bytes.
fn space(path: &str) -> io::Result<(u64, u64)> {
    let path = std::ffi::CString::new(path).unwrap();
    let mut answer: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid path and a place of the right size for the answer.
    if unsafe { libc::statvfs(path.as_ptr(), &mut answer) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let block = answer.f_frsize.max(1) as u64;
    let total = answer.f_blocks as u64 * block;
    Ok((total, total - answer.f_bfree as u64 * block))
}

/// The first line of the table both Linux and Redox keep: "cpu" and the ticks spent in each state, the
/// fourth of which is idleness. The lines "cpu0", "cpu1"... after it are counted to tell the processors.
fn processor() -> io::Result<(u64, u64, usize)> {
    let table = fs::read_to_string(if cfg!(target_os = "redox") { "/scheme/sys/stat" } else { "/proc/stat" })?;
    let first = table.lines().next().unwrap_or_default();
    let ticks: Vec<u64> = first.split_whitespace().skip(1).filter_map(|field| field.parse().ok()).collect();
    let total: u64 = ticks.iter().sum();
    let idle = ticks.get(3).copied().unwrap_or(0);
    let cores = table.lines().filter(|line| line.starts_with("cpu") && line.as_bytes().get(3).is_some_and(u8::is_ascii_digit)).count();
    Ok((total - idle, total, cores.max(1)))
}

#[cfg(target_os = "redox")]
fn memory() -> io::Result<(u64, u64)> {
    // As Redox's own `free` does: the memory scheme answers as a file system would, in blocks.
    space("/scheme/memory")
}

#[cfg(not(target_os = "redox"))]
fn memory() -> io::Result<(u64, u64)> {
    let table = fs::read_to_string("/proc/meminfo")?;
    let of = |name: &str| table.lines().find_map(|line| line.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024;
    let total = of("MemTotal:");
    Ok((total, total - of("MemAvailable:")))
}

/// Redox's table of what runs: a line each, the columns parted by spaces, the name last and the memory a
/// number and its unit ("64.8 KB").
#[cfg(target_os = "redox")]
fn processes() -> Vec<Value> {
    let Ok(table) = fs::read_to_string("/scheme/sys/context") else { return Vec::new() };
    let mut seen: Vec<Value> = Vec::new();
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // PID EUID EGID STAT CPU AFFINITY ACTTIME SCHTIME PRIVATE(2) SHARED(2) NAME...
        if fields.len() < 13 {
            continue;
        }
        let (Ok(pid), Ok(user)) = (fields[0].parse::<u64>(), fields[1].parse::<u64>()) else { continue };
        let unit = |name: &str| match name { "KB" => 1024.0, "MB" => 1024.0 * 1024.0, "GB" => 1024.0 * 1024.0 * 1024.0, _ => 1.0 };
        let memory = (fields[8].parse::<f64>().unwrap_or(0.0) * unit(fields[9])) as u64;
        let name = fields[12..].join(" ");
        // A process shows once for each of its threads: they are told as one, with the most any of them holds.
        if let Some(known) = seen.iter_mut().find(|known| known["pid"] == pid) {
            if known["memory"].as_u64().unwrap_or(0) < memory {
                known["memory"] = json!(memory);
            }
            known["threads"] = json!(known["threads"].as_u64().unwrap_or(1) + 1);
            continue;
        }
        // The kernel's own entries are not processes anyone started.
        if pid == 0 {
            continue;
        }
        seen.push(json!({ "pid": pid, "user": user, "name": name, "memory": memory, "threads": 1 }));
    }
    seen
}

#[cfg(not(target_os = "redox"))]
fn processes() -> Vec<Value> {
    let Ok(folder) = fs::read_dir("/proc") else { return Vec::new() };
    let mut seen = Vec::new();
    for entry in folder.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u64>().ok()) else { continue };
        let Ok(status) = fs::read_to_string(entry.path().join("status")) else { continue };
        let of = |name: &str| status.lines().find_map(|line| line.strip_prefix(name)).map(|rest| rest.trim().to_string());
        let number = |name: &str| of(name).and_then(|text| text.split_whitespace().next()?.parse::<u64>().ok());
        // Without memory of its own it is a thread of the kernel.
        let Some(memory) = number("VmRSS:") else { continue };
        seen.push(json!({ "pid": pid, "user": number("Uid:").unwrap_or(0), "name": of("Name:").unwrap_or_default(), "memory": memory * 1024, "threads": number("Threads:").unwrap_or(1) }));
    }
    seen
}

/// The apps installed on the system beyond the desktop's own: what Redox's packages leave in
/// `/usr/share/ui/apps`, a file each ("name=", "binary=", "icon=" lines, as Redox's own launcher reads
/// them), so that `pkg install` of a program with a window brings it to the dock. Not those the
/// desktop shows by itself already, nor what the image brings that is no use on Helox's desktop.
///
/// After them, the sites the person installed as apps in Firefox, from the entries it writes.
pub fn installed_apps() -> Value {
    let mut apps = installed_apps_in("/usr/share/ui/apps");
    if let (Value::Array(all), Ok(home)) = (&mut apps, std::env::var("HOME")) {
        all.extend(web_apps_in(&format!("{home}/.local/share/applications")));
    }
    apps
}

fn web_apps_in(folder: &str) -> Vec<Value> {
    let mut apps = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.file_name();
        let Some(id) = file.to_str().and_then(|file| file.strip_prefix("org.mozilla.firefox.webapp-")?.strip_suffix(".desktop")) else { continue };
        if id.len() != 36 || !id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-')) {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path()) else { continue };
        let of = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).map(str::trim).filter(|value| !value.is_empty());
        let Some(name) = of("Name=") else { continue };
        apps.push(json!({ "id": format!("webapp-{id}"), "name": name, "binary": "firefox", "picture": of("Icon=").filter(|icon| icon.starts_with('/')) }));
    }
    apps.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    apps
}

fn installed_apps_in(folder: &str) -> Value {
    const NOT_SHOWN: [&str; 7] = ["cosmic-files", "cosmic-term", "cosmic-edit", "netsurf-fb", "viewer", "ffplay", "redox_installer_gui"];
    let mut apps = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Some(id) = entry.file_name().to_str().map(str::to_string) else { continue };
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)) {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path()) else { continue };
        let of = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).map(str::trim).filter(|value| !value.is_empty());
        let (Some(name), Some(binary)) = (of("name="), of("binary=")) else { continue };
        if NOT_SHOWN.contains(&binary.rsplit('/').next().unwrap_or("")) {
            continue;
        }
        apps.push(json!({ "id": id, "name": name, "binary": binary }));
    }
    apps.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Value::Array(apps)
}

/// Whether the system runs from a live image, kept in memory, as when started from a USB stick: the kernel
/// tells where that image is to whoever reads its environment. Only such a system has itself to install.
pub fn is_live() -> bool {
    fs::read_to_string("/scheme/sys/env").is_ok_and(|told| told.lines().any(|line| line.strip_prefix("DISK_LIVE_SIZE=").is_some_and(|size| u64::from_str_radix(size.trim(), 16).is_ok_and(|size| size != 0))))
}

/// The machine's address on the network, its way out and who it asks for names. On Redox the address
/// and the way out are read from the network stack's own table of routes ("default via ROUTER dev eth0
/// src ADDRESS"): the files of `/etc/net` hold what the image was made with (10.0.2.15, a virtual
/// machine's address) until something writes them, and the gauge showed that on a real machine. Without
/// a way out, the first address of a network that is not the machine itself. Elsewhere only the address
/// is told, found by asking the system which one it would use.
pub fn network() -> io::Result<Value> {
    let kept = |name: &str| fs::read_to_string(format!("/etc/net/{name}")).ok().map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let routes = fs::read_to_string("/scheme/netcfg/route/list").unwrap_or_default();
    let (route_address, router, wireless) = from_routes(&routes);
    let address = if cfg!(target_os = "redox") {
        route_address
    } else {
        // Nothing is sent: a socket for datagrams only learns which address the system would send from.
        std::net::UdpSocket::bind("0.0.0.0:0").and_then(|socket| socket.connect("192.0.2.1:9").and_then(|()| socket.local_addr())).ok().map(|at| at.ip().to_string())
    };
    // An address of all zeros is what the system has before the network gave it one.
    let address = address.filter(|address| address != "0.0.0.0");
    // Bytes received and sent since the system started, as its network stack counts them (our change to
    // it); nothing where it does not say.
    let traffic = fs::read_to_string("/scheme/netcfg/traffic").ok();
    let mut counts = traffic.iter().flat_map(|text| text.split_whitespace()).map(|count| count.parse::<u64>().ok());
    let (received, sent) = (counts.next().flatten(), counts.next().flatten());
    let router = if cfg!(target_os = "redox") { router } else { kept("ip_router") };
    Ok(json!({ "address": address, "router": router, "names": kept("dns"), "wireless": wireless, "received": received, "sent": sent }))
}

/// What Redox's table of routes says (`/scheme/netcfg/route/list`, a route a line as "default via ROUTER
/// dev eth0 src ADDRESS"): the machine's address, its way out, and whether the way out is the wireless
/// card (the stack names it wlan0), for the sign on the desktop. Without a way out, the address is the
/// first of a network that is not the machine itself.
fn from_routes(routes: &str) -> (Option<String>, Option<String>, bool) {
    let after = |line: &str, word: &str| line.split_whitespace().skip_while(|part| *part != word).nth(1).map(str::to_string);
    let way_out = routes.lines().find(|line| line.starts_with("default via "));
    let address = way_out
        .and_then(|line| after(line, "src"))
        .or_else(|| routes.lines().filter(|line| !line.contains("dev loopback")).find_map(|line| after(line, "src")));
    let wireless = way_out.and_then(|line| after(line, "dev")).is_some_and(|device| device == "wlan0");
    (address, way_out.and_then(|line| after(line, "via")), wireless)
}

/// The wireless card as its driver describes it, in the two files of its scheme: `status`, a `name=value`
/// a line, and `networks`, a network a line as "bssid signal channel security name-in-hexadecimal".
/// `HELOX_WIFI` names another folder with the same two files, for trying the desktop where there is no
/// such driver. Without the files there is no card the system knows.
pub fn wifi() -> io::Result<Value> {
    wifi_in(&std::env::var("HELOX_WIFI").unwrap_or_else(|_| "/scheme/wifi".into()))
}

fn wifi_in(folder: &str) -> io::Result<Value> {
    let Ok(status) = fs::read_to_string(format!("{folder}/status")) else {
        return Ok(json!({ "present": false }));
    };
    let of = |name: &str| status.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')).map(str::trim).filter(|value| !value.is_empty());
    let named = |hex: &str| crate::connection::from_hex(hex);
    // The same name from several access points is one network to the person: the strongest stands for it.
    let mut networks: Vec<(String, i64, u64, String)> = Vec::new();
    for line in fs::read_to_string(format!("{folder}/networks")).unwrap_or_default().lines() {
        let mut words = line.split_whitespace();
        let (Some(_bssid), Some(signal), Some(channel), Some(security), Some(name)) = (words.next(), words.next(), words.next(), words.next(), words.next()) else { continue };
        let (Ok(signal), Ok(channel), Some(name)) = (signal.parse::<i64>(), channel.parse::<u64>(), named(name)) else { continue };
        if name.is_empty() {
            continue;
        }
        match networks.iter_mut().find(|known| known.0 == name) {
            Some(known) if known.1 >= signal => {}
            Some(known) => *known = (name, signal, channel, security.to_string()),
            None => networks.push((name, signal, channel, security.to_string())),
        }
    }
    networks.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(json!({
        "present": true,
        "state": of("state").unwrap_or("idle"),
        "ssid": of("ssid").and_then(named),
        "signal": of("signal").and_then(|value| value.parse::<i64>().ok()),
        "reason": of("reason"),
        "address": of("mac"),
        "networks": networks.into_iter().map(|(name, signal, channel, security)| json!({ "ssid": name, "signal": signal, "channel": channel, "security": security })).collect::<Vec<_>>(),
    }))
}

/// The sound of the machine: whether there is any, and how loud, 0 to 100. Redox's mixer (`audiod`) keeps
/// the loudness in `/scheme/audio/volume`, and is there only when the driver of a sound card started.
/// `HELOX_SOUND` names another folder with a `volume` file, for trying the desktop where there is none.
pub fn sound() -> io::Result<Value> {
    let Ok(told) = fs::read_to_string(format!("{}/volume", sound_folder())) else {
        return Ok(json!({ "present": false }));
    };
    Ok(json!({ "present": true, "volume": told.trim().parse::<u8>().unwrap_or(0).min(100) }))
}

/// Sets how loud, and plays a short note at the new loudness: the person hears what they chose.
pub fn set_volume(volume: u8) -> io::Result<Value> {
    let folder = sound_folder();
    fs::write(format!("{folder}/volume"), volume.min(100).to_string())?;
    if folder.starts_with("/scheme/") {
        std::thread::spawn(move || {
            let _ = note(&folder);
        });
    }
    sound()
}

fn sound_folder() -> String {
    std::env::var("HELOX_SOUND").unwrap_or_else(|_| "/scheme/audio".into())
}

/// A fifth of a second of one tone (660 Hz), rising and falling so that it does not click, as the mixer
/// takes sound: two channels of 16 bits, 44 100 times a second. The mixer takes a little at a time and
/// says "later" when it has enough.
fn note(folder: &str) -> io::Result<()> {
    use std::io::Write;
    const RATE: f32 = 44_100.0;
    const FRAMES: usize = 8820;
    let mut sound = Vec::with_capacity(FRAMES * 4);
    for frame in 0..FRAMES {
        let edge = (frame.min(FRAMES - frame) as f32 / 900.0).min(1.0);
        let sample = ((frame as f32 * 660.0 * std::f32::consts::TAU / RATE).sin() * edge * 14_000.0) as i16;
        sound.extend_from_slice(&sample.to_le_bytes());
        sound.extend_from_slice(&sample.to_le_bytes());
    }
    let mut mixer = fs::OpenOptions::new().write(true).open(folder)?;
    let mut rest = &sound[..];
    let mut patience = 400;
    while !rest.is_empty() && patience > 0 {
        match mixer.write(&rest[..rest.len().min(2048)]) {
            Ok(taken) if taken > 0 => rest = &rest[taken..],
            _ => {
                patience -= 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }
    // The mixer drops what a program has not yet played when the program closes: wait it out.
    std::thread::sleep(std::time::Duration::from_millis(120));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let at = std::env::temp_dir().join(format!("helox-bridge-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        at
    }

    #[test]
    fn routes_give_the_address_the_way_out_and_the_card() {
        let cable = "default via 192.168.1.1 dev eth0 src 192.168.1.75\n127.0.0.0/8  dev loopback src 127.0.0.1\n192.168.1.0/24  dev eth0 src 192.168.1.75\n";
        assert_eq!(from_routes(cable), (Some("192.168.1.75".into()), Some("192.168.1.1".into()), false));
        let air = "default via 192.168.1.1 dev wlan0 src 192.168.1.68\n";
        assert_eq!(from_routes(air), (Some("192.168.1.68".into()), Some("192.168.1.1".into()), true));
    }

    #[test]
    fn without_a_way_out_the_address_is_one_that_is_not_the_machine_itself() {
        let routes = "127.0.0.0/8  dev loopback src 127.0.0.1\n10.0.2.0/24  dev eth0 src 10.0.2.15\n";
        assert_eq!(from_routes(routes), (Some("10.0.2.15".into()), None, false));
        assert_eq!(from_routes("127.0.0.0/8  dev loopback src 127.0.0.1\n"), (None, None, false));
        assert_eq!(from_routes(""), (None, None, false));
    }

    #[test]
    fn sites_installed_in_firefox_are_apps() {
        let at = std::env::temp_dir().join(format!("webdesk-web-apps-{}", std::process::id()));
        fs::create_dir_all(&at).unwrap();
        let id = "d6e95bfd-b2a3-44f8-87b3-52e48a029485";
        fs::write(at.join(format!("org.mozilla.firefox.webapp-{id}.desktop")), "[Desktop Entry]\nType=Application\nName=Squoosh\nIcon=/home/user/a/icons/x.png\nExec=\"/usr/lib/firefox/dummy\"\n").unwrap();
        fs::write(at.join("org.mozilla.firefox.webapp-nonsense.desktop"), "Name=No\n").unwrap();
        fs::write(at.join("other.desktop"), "Name=No\n").unwrap();
        let apps = web_apps_in(at.to_str().unwrap());
        fs::remove_dir_all(&at).unwrap();
        assert_eq!(apps, [json!({ "id": format!("webapp-{id}"), "name": "Squoosh", "binary": "firefox", "picture": "/home/user/a/icons/x.png" })]);
    }

    #[test]
    fn installed_apps_are_read_and_the_desktops_own_left_out() {
        let at = folder("apps");
        fs::write(at.join("neverball"), "name=Neverball\nbinary=/usr/games/neverball/neverball\nicon=x\n").unwrap();
        fs::write(at.join("a-game"), "name=A game\nbinary=/usr/bin/agame\n").unwrap();
        fs::write(at.join("cosmic-files"), "name=Files\nbinary=/usr/bin/cosmic-files\n").unwrap();
        fs::write(at.join("nameless"), "binary=/usr/bin/x\n").unwrap();
        fs::write(at.join("bad name"), "name=Bad\nbinary=/usr/bin/bad\n").unwrap();
        let apps = installed_apps_in(at.to_str().unwrap());
        let ids: Vec<&str> = apps.as_array().unwrap().iter().map(|app| app["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["a-game", "neverball"], "sorted by name, without the file manager, an entry with no name, a file name with a space");
        assert_eq!(installed_apps_in("/no/such/folder"), Value::Array(vec![]));
        fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn the_wireless_card_and_its_networks_are_read() {
        let at = folder("wifi");
        assert_eq!(wifi_in(at.to_str().unwrap()).unwrap()["present"], false);
        // "HeloxNet" heard from two access points: the strongest stands for it. Broken lines are passed over.
        fs::write(at.join("status"), "state=connected\nssid=48656c6f784e6574\nsignal=-40\nmac=02:00:00:12:34:56\nreason=\n").unwrap();
        fs::write(
            at.join("networks"),
            "aa:bb:cc:00:00:01 -70 11 wpa2 48656c6f784e6574\naa:bb:cc:00:00:02 -40 6 wpa2 48656c6f784e6574\naa:bb:cc:00:00:03 -60 1 open 434146452d4c49565245\nbroken line\naa:bb:cc:00:00:04 -50 3 wpa2 zz\n",
        )
        .unwrap();
        let told = wifi_in(at.to_str().unwrap()).unwrap();
        assert_eq!(told["present"], true);
        assert_eq!(told["state"], "connected");
        assert_eq!(told["ssid"], "HeloxNet");
        assert_eq!(told["signal"], -40);
        assert_eq!(told["reason"], Value::Null);
        let networks = told["networks"].as_array().unwrap();
        assert_eq!(networks.len(), 2);
        assert_eq!((networks[0]["ssid"].as_str(), networks[0]["signal"].as_i64(), networks[0]["channel"].as_u64()), (Some("HeloxNet"), Some(-40), Some(6)));
        assert_eq!((networks[1]["ssid"].as_str(), networks[1]["security"].as_str()), (Some("CAFE-LIVRE"), Some("open")));
        fs::remove_dir_all(at).unwrap();
    }
}
