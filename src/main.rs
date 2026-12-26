#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::unwrap_used
    )
)]

use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::block::{Block, Options, TICK};
use crate::config::Config;

mod block;
mod config;
mod xorg;

struct Slot {
    name: &'static str,
    block: Box<dyn Block>,
    prev: Option<String>,
    opts: Options,
    due: Instant,
}

/// Builds the blocks named in `only`, or the configured list when it is empty.
fn rebuild(cfg: &Config, only: &[String], live: Vec<Slot>, home: &str) -> Vec<Slot> {
    let mut old: HashMap<&'static str, Slot> = live.into_iter().map(|s| (s.name, s)).collect();
    let now = Instant::now();
    let names = if only.is_empty() { &cfg.blocks } else { only };

    names
        .iter()
        .filter_map(|name| {
            let Some(name) = block::canonical(name) else {
                eprintln!("unknown block {name:?}, skipping");
                return None;
            };
            if let Some(mut slot) = old.remove(name) {
                slot.opts = cfg.options(name);
                slot.due = now;
                return Some(slot);
            }
            match block::build(name, home)? {
                Ok(block) => Some(Slot {
                    name,
                    block,
                    prev: None,
                    opts: cfg.options(name),
                    due: now,
                }),
                Err(e) => {
                    eprintln!("{name} disabled because of {e}");
                    None
                }
            }
        })
        .collect()
}

/// `ministatus click BLOCK BUTTON` becomes the shell command bound in `[block.BLOCK.click]`.
fn click(path: &Path, args: &[String]) -> Result<(), anyhow::Error> {
    let [block, button] = args else {
        anyhow::bail!("usage: ministatus click BLOCK left|right");
    };
    let cfg = Config::load(path)?;
    let Some(cmd) = cfg.click_command(block, button.parse()?) else {
        anyhow::bail!("no {button} click configured for {block}");
    };
    // exec only returns if it failed
    Err(Command::new("sh").arg("-c").arg(cmd).exec().into())
}

fn main() -> Result<(), anyhow::Error> {
    let home = std::env::var("HOME")?;
    let path = Config::path(&home);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "click"
    {
        return click(&path, rest);
    }

    let debug = std::env::var("DEBUG").is_ok_and(|v| v == "1");
    // --stdout prints one line per change instead of setting the X root name, e.g. for waybar
    let stdout = args.iter().any(|a| a == "--stdout");
    // other arguments pick the blocks to show, e.g. one block per waybar module to click on
    let only: Vec<String> = args.into_iter().filter(|a| a != "--stdout").collect();
    let window = (!debug && !stdout).then(xorg::Window::new);

    let mut seen = config::mtime(&path);
    let mut cfg = Config::load(&path).unwrap_or_else(|e| {
        eprintln!("failed to read {}: {e}", path.display());
        Config::default()
    });
    let mut blocks = rebuild(&cfg, &only, Vec::new(), &home);

    let mut shown: Option<String> = None;
    let mut next_tick = Instant::now() + TICK;

    loop {
        let start = Instant::now();

        let mtime = config::mtime(&path);
        if mtime != seen {
            seen = mtime;
            match Config::load(&path) {
                Ok(v) => {
                    cfg = v;
                    blocks = rebuild(&cfg, &only, blocks, &home);
                }
                Err(e) => eprintln!("failed to read {}: {e}", path.display()),
            }
        }

        for slot in &mut blocks {
            if slot.due > start {
                continue;
            }
            slot.due = start + slot.block.interval();
            if let Ok(v) = slot.block.run(&slot.opts) {
                slot.prev = v;
            }
        }

        let text = blocks
            .iter()
            .filter_map(|s| s.prev.as_deref())
            .collect::<Vec<_>>()
            .join(&cfg.separator);

        if debug {
            eprintln!("Elapsed: {:.2?}", start.elapsed());
        }

        if shown.as_deref() != Some(text.as_str()) {
            match &window {
                Some(w) => {
                    if let Err(e) = w.set_title(&text) {
                        eprintln!("failed to write to window: {e}");
                    }
                }
                None => println!("{text}"),
            }
            shown = Some(text);
        }

        let now = Instant::now();
        if next_tick <= now {
            next_tick = now + TICK;
        } else {
            std::thread::sleep(next_tick - now);
            next_tick += TICK;
        }
    }
}
