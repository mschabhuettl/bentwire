//! A-THEME-1: a malformed balloon theme (theme.toml or a picture) fails to load, never
//! panics. `BENTWIRE_FUZZ_ROUNDS` raises the mutations per file.

use agent_fixtures::fuzz::{fuzz, rounds};
use bentwire_render::canvas::RgbaImage;
use bentwire_render::scene::write_png;
use bentwire_render::theme::Theme;

#[test]
fn theme_malformed_never_panics() {
    let dir = std::env::temp_dir().join(format!("bentwire-theme-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let toml = "format = 1\nname = \"Fuzz\"\n[buttons.small]\nleft = \"l.png\"\nmiddle = \"m.png\"\n\
                right = \"l.png\"\nframes = [\"normal\", \"hot\"]\n[bullets]\nlabel = \"b.png\"\n\
                label_frames = [\"a\"]\n[icons]\ninfo = \"i.png\"\n";
    std::fs::write(dir.join("theme.toml"), toml).unwrap();
    let mut img = RgbaImage::new(10, 22);
    img.data
        .iter_mut()
        .enumerate()
        .for_each(|(i, b)| *b = i as u8);
    write_png(&dir.join("l.png"), &img).unwrap();
    write_png(&dir.join("b.png"), &RgbaImage::new(8, 8)).unwrap();
    write_png(&dir.join("i.png"), &RgbaImage::new(32, 32)).unwrap();
    // An indexed picture too: the palette path of the decoder.
    let mut m = Vec::new();
    {
        let mut e = png::Encoder::new(&mut m, 4, 22);
        e.set_color(png::ColorType::Indexed);
        e.set_depth(png::BitDepth::Eight);
        e.set_palette((0..12).collect::<Vec<u8>>());
        e.set_trns(vec![0, 128]);
        e.write_header()
            .unwrap()
            .write_image_data(&[0, 1, 2, 3].repeat(22))
            .unwrap();
    }
    std::fs::write(dir.join("m.png"), &m).unwrap();
    assert!(Theme::load(&dir).is_ok());
    for file in ["theme.toml", "l.png", "m.png"] {
        let good = std::fs::read(dir.join(file)).unwrap();
        fuzz(file, &good, rounds(300), &|b| {
            std::fs::write(dir.join(file), b).unwrap();
            let _ = Theme::load(&dir);
        });
        std::fs::write(dir.join(file), good).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
