//! The parts of the host that are plain arithmetic, with no window or Wayland in them: kept apart so that
//! their tests run on the build machine (`hosttest/`), where Orbital's library has no window to open.

/// A key's number as programs for Linux know it, from the number Orbital gives it. The two agree on
/// the main block of the keyboard; Orbital has numbers of its own for the keypad and gives the arrows
/// and their neighbours the numbers the keypad has on Linux.
pub fn key_number(scancode: u8) -> u32 {
    match scancode {
        orbclient::K_HOME => 102,
        orbclient::K_UP => 103,
        orbclient::K_PGUP => 104,
        orbclient::K_LEFT => 105,
        orbclient::K_RIGHT => 106,
        orbclient::K_END => 107,
        orbclient::K_DOWN => 108,
        orbclient::K_PGDN => 109,
        orbclient::K_INS => 110,
        orbclient::K_DEL => 111,
        orbclient::K_NUM_0 => 82,
        orbclient::K_NUM_1 => 79,
        orbclient::K_NUM_2 => 80,
        orbclient::K_NUM_3 => 81,
        orbclient::K_NUM_4 => 75,
        orbclient::K_NUM_5 => 76,
        orbclient::K_NUM_6 => 77,
        orbclient::K_NUM_7 => 71,
        orbclient::K_NUM_8 => 72,
        orbclient::K_NUM_9 => 73,
        orbclient::K_NUM_PERIOD => 83,
        orbclient::K_NUM_PLUS => 78,
        orbclient::K_NUM_MINUS => 74,
        orbclient::K_NUM_ASTERISK => 55,
        orbclient::K_NUM_SLASH => 98,
        orbclient::K_NUM_ENTER => 96,
        orbclient::K_PRTSC => 99,
        orbclient::K_LEFT_SUPER => 125,
        orbclient::K_RIGHT_SUPER => 126,
        orbclient::K_APP => 127,
        orbclient::K_VOLUME_TOGGLE => 113,
        orbclient::K_VOLUME_DOWN => 114,
        orbclient::K_VOLUME_UP => 115,
        same => same as u32,
    }
}

/// `over`, whose colours are already multiplied by its alpha, on top of `under`.
pub fn blend(over: u32, under: u32, alpha: u32) -> u32 {
    let rest = 255 - alpha;
    let red_blue = (under & 0x00FF_00FF) * rest + 0x0080_0080;
    let red_blue = ((red_blue + ((red_blue >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF;
    let green = ((under >> 8) & 0xFF) * rest + 0x80;
    let green = ((green + (green >> 8)) >> 8) & 0xFF;
    0xFF00_0000 | ((over & 0x00FF_FFFF).wrapping_add(red_blue | (green << 8)) & 0x00FF_FFFF)
}

/// The names text goes by among the programs of Wayland, the one to ask for first.
pub const TEXT_TYPES: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "TEXT", "STRING"];

/// The type to ask for the text of what was copied in, from those it comes in. None: it has no text.
pub fn text_type(offered: &[String]) -> Option<String> {
    TEXT_TYPES.iter().find(|name| offered.iter().any(|one| one == *name)).map(|name| name.to_string())
}

/// The text in what Orbital's clipboard holds, if it holds text.
pub fn copied_text(held: &[u8]) -> Option<String> {
    let text = held.strip_prefix(b"t")?;
    (!text.is_empty()).then(|| String::from_utf8_lossy(text).into_owned())
}

/// A site installed as an app in Firefox.
#[derive(Debug, PartialEq)]
pub struct WebApp {
    pub id: String,
    pub address: String,
    /// Which of Firefox's containers its cookies are kept in; 0 for none.
    pub container: u32,
}

impl WebApp {
    /// What Firefox is started with to open it.
    pub fn arguments(&self) -> [String; 6] {
        ["-taskbar-tab", &self.id, "-new-window", &self.address, "-container", &self.container.to_string()].map(str::to_string)
    }

    /// The same, as it is asked of a Firefox that runs.
    pub fn request(&self) -> String {
        format!("app {} {} {}", self.id, self.container, self.address)
    }
}

/// Firefox names each app by a UUID.
pub fn is_web_app(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// The app that Firefox's entry for it tells of. Its line `Exec=` has Firefox's own arguments, each in quotes, with
/// a backslash before a character that means something there.
pub fn desktop_entry(id: &str, entry: &str) -> Option<WebApp> {
    let line = entry.lines().find_map(|line| line.strip_prefix("Exec="))?;
    let (mut words, mut word, mut quoted) = (Vec::new(), String::new(), false);
    // The file itself writes a backslash as two.
    let line = line.replace("\\\\", "\\");
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if quoted => words.push(std::mem::take(&mut word)),
            '\\' if quoted => word.extend(letters.next()),
            _ if quoted => word.push(letter),
            _ => {}
        }
        quoted ^= letter == '"';
    }
    let after = |name: &str| words.iter().position(|word| word == name).and_then(|at| words.get(at + 1));
    let address = after("-new-window")?.replace("%%", "%");
    let plain = ["https://", "http://"].iter().any(|start| address.starts_with(start)) && !address.contains(|letter: char| letter.is_whitespace() || letter.is_control());
    plain.then(|| WebApp { id: id.to_string(), address, container: after("-container").and_then(|number| number.parse().ok()).unwrap_or(0) })
}

#[cfg(test)]
mod tests {
    use super::{blend, copied_text, desktop_entry, is_web_app, key_number, text_type, WebApp};

    #[test]
    fn a_web_app_is_read_from_firefoxs_entry() {
        let id = "d6e95bfd-b2a3-44f8-87b3-52e48a029485";
        assert!(is_web_app(id) && !is_web_app("../../etc/passwd") && !is_web_app(""));
        let entry = |address: &str| format!("[Desktop Entry]\nType=Application\nName=Squoosh\nExec=\"/usr/lib/firefox/dummy\" \"-taskbar-tab\" \"{id}\" \"-new-window\" \"{address}\" \"-profile\" \"/home/user/a b\" \"-container\" \"2\"\n");
        let app = |address: &str| WebApp { id: id.into(), address: address.into(), container: 2 };
        assert_eq!(desktop_entry(id, &entry("https://squoosh.app/?a=1&b=2")), Some(app("https://squoosh.app/?a=1&b=2")));
        assert_eq!(desktop_entry(id, &entry("https://a.b/%%20\\\\$x")), Some(app("https://a.b/%20$x")));
        assert_eq!(desktop_entry(id, &entry("file:///etc/passwd")), None);
        assert_eq!(desktop_entry(id, "[Desktop Entry]\nName=x\n"), None);
        assert_eq!(app("https://a.b/").request(), format!("app {id} 2 https://a.b/"));
    }

    #[test]
    fn the_text_is_asked_for_in_the_best_type() {
        let offered = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(text_type(&offered(&["text/html", "text/plain", "UTF8_STRING"])).as_deref(), Some("UTF8_STRING"));
        assert_eq!(text_type(&offered(&["image/png"])), None);
    }

    #[test]
    fn only_text_is_taken_from_the_clipboard() {
        assert_eq!(copied_text("tação".as_bytes()).as_deref(), Some("ação"));
        assert_eq!(copied_text(b"t"), None);
        assert_eq!(copied_text(b""), None);
        assert_eq!(copied_text(b"ddata:x-special/gnome-copied-files,copy"), None);
    }

    #[test]
    fn opaque_covers_and_clear_shows_what_is_under() {
        assert_eq!(blend(0x00FF_0000, 0xFF00_00FF, 255), 0xFFFF_0000);
        assert_eq!(blend(0x0000_0000, 0xFF12_3456, 0), 0xFF12_3456);
    }

    #[test]
    fn half_way_is_the_mean_and_the_result_is_always_opaque() {
        // White at half strength (its colours already multiplied: 0x80 each) over black is mid grey.
        assert_eq!(blend(0x0080_8080, 0xFF00_0000, 128), 0xFF80_8080);
        let grey = blend(0, 0xFFFF_FFFF, 128);
        assert_eq!(grey >> 24, 0xFF);
        for shift in [0, 8, 16] {
            assert!((126..=128).contains(&((grey >> shift) & 0xFF)), "{grey:#x}");
        }
    }

    #[test]
    fn no_channel_spills_into_the_next() {
        for alpha in 0..=255u32 {
            let over = (alpha << 16) | (alpha << 8) | alpha;
            let out = blend(over, 0xFFFF_FFFF, alpha);
            assert_eq!(out >> 24, 0xFF);
            for shift in [0, 8, 16] {
                assert!((out >> shift) & 0xFF >= 0xFE, "alpha {alpha}: {out:#x}");
            }
        }
    }

    #[test]
    fn the_main_block_keeps_its_numbers() {
        // Escape, the digits, the letters, Enter, the space bar: the same on Orbital and on Linux.
        for scancode in [1u8, 2, 11, 16, 30, 28, 57] {
            assert_eq!(key_number(scancode), u32::from(scancode));
        }
    }

    #[test]
    fn the_arrows_and_the_keypad_get_linuxs_numbers() {
        assert_eq!(key_number(orbclient::K_UP), 103);
        assert_eq!(key_number(orbclient::K_DOWN), 108);
        assert_eq!(key_number(orbclient::K_LEFT), 105);
        assert_eq!(key_number(orbclient::K_RIGHT), 106);
        assert_eq!(key_number(orbclient::K_DEL), 111);
        assert_eq!(key_number(orbclient::K_NUM_ENTER), 96);
        assert_eq!(key_number(orbclient::K_NUM_0), 82);
    }
}
