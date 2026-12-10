//! A minimal CLI built on the `k668` crate, meant as a template for your own CLI or TUI.
//!
//! ```text
//! cargo run --example k668-mini -- info
//! cargo run --example k668-mini -- effects
//! cargo run --example k668-mini -- effect stars 3 4          # effect [speed 0-4] [brightness 0-4]
//! cargo run --example k668-mini -- color '#ff6000'
//! cargo run --example k668-mini -- paint W,A,S,D=red ESC=white
//! cargo run --example k668-mini -- keys
//! cargo run --example k668-mini -- bind CAPSLOCK LCTRL       # add --fn for the Fn layer
//! cargo run --example k668-mini -- reset-keys
//! cargo run --example k668-mini -- macro 1 "ctrl+c, 200ms, ctrl+v"
//! cargo run --example k668-mini -- bind PAUSE macro:1
//! cargo run --example k668-mini -- macros
//! cargo run --example k668-mini -- live wave|spiral|breathe|cycle|music   # press Enter to stop
//! cargo run --example k668-mini -- backup my.json
//! cargo run --example k668-mini -- restore my.json|original
//! cargo run --example k668-mini -- metaglow                  # Ctrl+C to stop
//! ```

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use k668::{
    Backup, ColorChoice, Effect, EffectSettings, Error, Key, KeyAction, Layer, LiveEffect, Macro, Result, Rgb, K668,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn arg<'a>(args: &'a [String], i: usize, what: &str) -> Result<&'a str> {
    args.get(i).map(String::as_str).ok_or_else(|| Error::Invalid(format!("missing {what}")))
}

fn number(s: &str, what: &str) -> Result<u8> {
    s.parse().map_err(|_| Error::Invalid(format!("{what} must be a number, got {s:?}")))
}

/// A stop flag that is set when the user presses Enter.
fn stop_on_enter() -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_line(&mut String::new());
        flag.store(true, Ordering::Relaxed);
    });
    eprintln!("running, press Enter to stop");
    stop
}

fn run(args: &[String]) -> Result<()> {
    let cmd = args.first().map_or("info", String::as_str);

    // commands that don't need an open keyboard
    match cmd {
        "effects" => {
            for e in Effect::ALL {
                println!("{:3}  {:16} speed: {:5}  colour: {}", e.code(), e, e.has_speed(), e.has_color());
            }
            return Ok(());
        }
        "metaglow" => {
            let stop = AtomicBool::new(false);
            return k668::metaglow::run(&k668::metaglow::Colors::default(), &stop, |m| eprintln!("{m}"));
        }
        _ => {}
    }

    let kb = K668::open()?;
    match cmd {
        "info" => {
            println!("device: {}", kb.path().display());
            println!("{}", serde_json::to_string_pretty(&kb.lighting()?)?);
        }
        "effect" => {
            let effect: Effect = arg(args, 1, "effect")?.parse()?;
            if effect == Effect::Off {
                kb.set_effect(effect)?;
            } else {
                let defaults = EffectSettings { color: ColorChoice::Rainbow, speed: 2, brightness: 4 };
                let mut s = kb.effect_settings(effect)?.unwrap_or(defaults);
                if let Some(v) = args.get(2) {
                    s.speed = number(v, "speed")?;
                }
                if let Some(v) = args.get(3) {
                    s.brightness = number(v, "brightness")?;
                }
                kb.set_effect_with(effect, s)?;
            }
        }
        "color" => kb.set_solid_color(arg(args, 1, "colour")?.parse()?)?,
        "paint" => {
            let mut keys = Vec::new();
            for item in &args[1..] {
                let (names, color) =
                    item.split_once('=').ok_or_else(|| Error::Invalid(format!("use KEY,KEY=colour, got {item:?}")))?;
                let color: Rgb = color.parse()?;
                for name in names.split(',') {
                    keys.push((name.parse::<Key>()?, color));
                }
            }
            kb.set_custom_colors(0, Some(Rgb::BLACK), &keys, true)?;
        }
        "keys" => {
            for b in kb.key_bindings()? {
                let fn_layer = b.fn_layer.map(|f| format!("Fn: {f}")).unwrap_or_default();
                println!("{:14} {:24} {fn_layer}", b.key, b.base.to_string());
            }
        }
        "bind" => {
            let key: Key = arg(args, 1, "key")?.parse()?;
            let action: KeyAction = arg(args, 2, "action")?.parse()?;
            let layer = if args.iter().any(|a| a == "--fn") { Layer::Fn } else { Layer::Base };
            if kb.set_key_action(key, layer, action)? {
                eprintln!("note: {key} lost its Fn-layer function (macros must live in the main matrix)");
            }
            println!("{key} -> {action}");
        }
        "reset-keys" => kb.reset_all_keys()?,
        "macro" => {
            let slot = number(arg(args, 1, "slot")?, "slot")?;
            kb.set_macro(slot, Some(&Macro::parse(arg(args, 2, "sequence")?)?))?;
        }
        "macros" => {
            for (slot, m) in (1..).zip(kb.macros()?) {
                if let Some(m) = m {
                    println!("[{slot:2}] x{}: {m}", m.repeat);
                }
            }
        }
        "live" => {
            let effect = match args.get(1).map_or("wave", String::as_str) {
                "music" => return kb.run_music(1.0, &stop_on_enter()),
                "spiral" => LiveEffect::Spiral { speed: 0.25 },
                "breathe" => LiveEffect::Breathe { color: Rgb::new(0, 150, 255) },
                "cycle" => LiveEffect::Cycle,
                _ => LiveEffect::Wave { speed: 0.25 },
            };
            kb.run_live(30, &stop_on_enter(), |t| effect.frame(t))?;
        }
        "backup" => kb.backup()?.save(arg(args, 1, "file")?)?,
        "restore" => match arg(args, 1, "file")? {
            "original" => kb.restore_original()?,
            file => kb.restore(&Backup::load(file)?)?,
        },
        other => return Err(Error::Invalid(format!("unknown command {other:?}"))),
    }
    Ok(())
}
