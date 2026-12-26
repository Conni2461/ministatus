//! Clicks on the status line. Waybar only passes the click position, as a percentage of
//! the module width (`{x}`), so the running process records which blocks it shows.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use unicode_width::UnicodeWidthStr;

use crate::config::Config;

pub fn layout_path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("ministatus-layout"))
}

/// Writes one `NAME TEXT` line per shown block through a per-process temp file, so
/// readers never see a torn file.
pub fn save(path: &Path, blocks: &[(&str, &str)]) -> std::io::Result<()> {
    let lines: String = blocks
        .iter()
        .map(|(n, t)| [n, " ", t, "\n"].concat())
        .collect();
    let tmp = path.with_extension(std::process::id().to_string());
    std::fs::write(&tmp, lines)?;
    std::fs::rename(tmp, path)
}

/// The block under `percent` of the line's width. Widths are counted in monospace columns
/// (emoji take two) as an estimate of the rendered width, and each block owns half of the
/// separators next to it.
#[allow(clippy::cast_precision_loss)]
fn hit<'a>(blocks: &[(&'a str, &str)], separator: &str, percent: f64) -> Option<&'a str> {
    let sep = separator.width() as f64;
    let total = blocks
        .iter()
        .map(|(_, t)| t.width() as f64 + sep)
        .sum::<f64>()
        - sep;
    let mut end = 0.0;
    blocks.iter().find_map(|(name, text)| {
        end += text.width() as f64 + sep;
        (percent <= 100.0 * (end - sep / 2.0) / total).then_some(*name)
    })
}

pub fn run(config_path: &Path, args: &[String]) -> Result<(), anyhow::Error> {
    let [button, x] = args else {
        anyhow::bail!("usage: ministatus click left|right X");
    };
    let path = layout_path().ok_or_else(|| anyhow::anyhow!("XDG_RUNTIME_DIR is not set"))?;
    let layout = std::fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("failed to read {}: {e}", path.display()))?;
    let blocks: Vec<(&str, &str)> = layout.lines().filter_map(|l| l.split_once(' ')).collect();
    let percent = x
        .parse()
        .map_err(|_| anyhow::anyhow!("X must be a number, got {x:?}"))?;
    let cfg = Config::load(config_path)?;
    let Some(block) = hit(&blocks, &cfg.separator, percent) else {
        anyhow::bail!("no block at {x}%");
    };
    let Some(cmd) = cfg.click_command(block, button.parse()?) else {
        anyhow::bail!("no {button} click configured for {block}");
    };
    // exec only returns if it failed
    Err(Command::new("sh").arg("-c").arg(cmd).exec().into())
}

#[cfg(test)]
mod tests {
    use super::hit;

    #[test]
    fn a_click_finds_the_block_and_splits_separators_between_neighbours() {
        // widths 4, 6 and 8 (🔊 and 🕛 take two) with two 3-wide separators: 24 columns,
        // so cpu ends at 22.9% and pulse at 60.4%
        let blocks = [("cpu", "⚙ 3%"), ("pulse", "🔊 45%"), ("clock", "🕛 12:00")];
        let at = |x| hit(&blocks, " | ", x);
        assert_eq!(at(0.0), Some("cpu"));
        assert_eq!(at(22.0), Some("cpu"));
        assert_eq!(at(23.0), Some("pulse"));
        assert_eq!(at(60.0), Some("pulse"));
        assert_eq!(at(61.0), Some("clock"));
        assert_eq!(at(100.0), Some("clock"));
    }
}
