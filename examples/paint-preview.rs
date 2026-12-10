//! Live-preview a per-key design on the keyboard, then save it to custom group 0 on Enter.
//!
//! Shows the pattern a GUI or TUI colour editor would use: send cheap live frames while the user edits,
//! and write flash only once at the end.
//!
//! ```text
//! cargo run --example paint-preview
//! ```

use k668::{Frame, Key, Rgb, K668};

fn main() -> k668::Result<()> {
    let kb = K668::open()?;

    // a gradient from left to right, with WASD highlighted
    let design = Frame::from_fn(|key| {
        let (x, _) = key.center();
        if ["W", "A", "S", "D"].contains(&key.name()) {
            Rgb::WHITE
        } else {
            Rgb::new(255, 0, 80).lerp(Rgb::new(0, 80, 255), x)
        }
    });
    kb.send_frame(&design)?;

    println!("previewing; press Enter to save to custom group 0, or Ctrl+C to discard");
    std::io::stdin().read_line(&mut String::new())?;

    let keys: Vec<(Key, Rgb)> = Key::all().map(|k| (k, design.get(k))).collect();
    kb.set_custom_colors(0, None, &keys, true)?;
    println!("saved");
    Ok(())
}
