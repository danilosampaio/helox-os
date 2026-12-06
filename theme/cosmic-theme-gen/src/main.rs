// Writes the theme the COSMIC apps read (the file manager, the terminal, the text editor) with Helox's
// colours: cosmic-theme-gen FOLDER leaves FOLDER/cosmic/com.system76.CosmicTheme.Dark/v2/, one file to a setting.
// The image has FOLDER/cosmic as /usr/share/cosmic, where the apps look when the person has no theme of
// their own. The colours are those of shell/src/shell.css.
use cosmic_config::{Config, CosmicConfigEntry};
use cosmic_theme::{CornerRadii, ThemeBuilder, palette::{Srgb, Srgba}};

fn rgb(hex: u32) -> Srgb {
    Srgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8).into_format()
}

fn main() {
    let folder = std::env::args().nth(1).expect("usage: cosmic-theme-gen FOLDER");
    let opaque = |hex| Srgba::from(rgb(hex));
    let mut builder = ThemeBuilder::dark();
    builder.secondary_container_bg = Some(opaque(0x0b2733));
    let theme = builder
        .accent(rgb(0x22e3ff))
        .bg_color(opaque(0x030b12))
        .primary_container_bg(opaque(0x051620))
        .neutral_tint(rgb(0x22e3ff))
        .text_tint(rgb(0xd7f9ff))
        .destructive(rgb(0xff8a2a))
        // Helox's corners are nearly square.
        .corner_radii(CornerRadii {
            radius_0: [0.0; 4],
            radius_xs: [2.0; 4],
            radius_s: [2.0; 4],
            radius_m: [2.0; 4],
            radius_l: [2.0; 4],
            radius_xl: [2.0; 4],
        })
        .build();
    let config = Config::with_custom_path(cosmic_theme::DARK_THEME_ID, cosmic_theme::Theme::VERSION, folder.clone().into()).expect("cannot open the folder");
    theme.write_entry(&config).expect("cannot write the theme");
    // Without this setting the apps never look at the theme: they take their own built-in dark one.
    let mode = std::path::Path::new(&folder).join("cosmic/com.system76.CosmicTheme.Mode/v1");
    std::fs::create_dir_all(&mode).expect("cannot make the mode's folder");
    std::fs::write(mode.join("is_dark"), "true").expect("cannot write the mode");
}
