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

#[cfg(test)]
mod tests {
    use super::{blend, key_number};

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
