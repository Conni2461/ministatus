use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

use crate::block;

const DEFAULT_SEPARATOR: &str = " | ";

/// Mouse buttons a block can bind a command to; the names double as config keys and CLI args.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
}

impl std::str::FromStr for Button {
    type Err = serde::de::value::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::deserialize(serde::de::IntoDeserializer::into_deserializer(s))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockConfig {
    pub compact: Option<bool>,
    pub target: Option<String>,
    /// Shell command per button, run by `ministatus click`.
    #[serde(default)]
    pub click: HashMap<Button, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_blocks")]
    pub blocks: Vec<String>,
    #[serde(default = "default_separator")]
    pub separator: String,
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub block: HashMap<String, BlockConfig>,
}

fn default_blocks() -> Vec<String> {
    crate::block::ALL.iter().map(|v| (*v).to_owned()).collect()
}

fn default_separator() -> String {
    DEFAULT_SEPARATOR.to_owned()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            blocks: default_blocks(),
            separator: default_separator(),
            compact: false,
            block: HashMap::new(),
        }
    }
}

impl Config {
    pub fn options(&self, name: &str) -> block::Options {
        let table = self.block.get(name);
        block::Options {
            compact: table.and_then(|b| b.compact).unwrap_or(self.compact),
            target: table.and_then(|b| b.target.clone()),
        }
    }

    pub fn click_command(&self, name: &str, button: Button) -> Option<&str> {
        self.block.get(name)?.click.get(&button).map(String::as_str)
    }

    pub fn path(home: &str) -> PathBuf {
        let base = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{home}/.config"));
        PathBuf::from(base).join("ministatus/config.toml")
    }

    pub fn load(path: &Path) -> Result<Self, anyhow::Error> {
        match std::fs::read_to_string(path) {
            Ok(v) => Ok(toml::from_str(&v)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
}

pub fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::{Button, Config, DEFAULT_SEPARATOR, default_blocks};

    #[test]
    fn empty_config_keeps_every_default() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.blocks, default_blocks());
        assert_eq!(c.separator, DEFAULT_SEPARATOR);
    }

    #[test]
    fn block_list_replaces_the_default_and_keeps_its_order() {
        let c: Config = toml::from_str(r#"blocks = ["clock", "cpu"]"#).unwrap();
        assert_eq!(c.blocks, ["clock", "cpu"]);
        assert_eq!(c.separator, DEFAULT_SEPARATOR);
    }

    #[test]
    fn separator_alone_leaves_the_block_list_intact() {
        let c: Config = toml::from_str(r#"separator = " · ""#).unwrap();
        assert_eq!(c.blocks, default_blocks());
        assert_eq!(c.separator, " · ");
    }

    #[test]
    fn unknown_block_names_survive_parsing() {
        let c: Config = toml::from_str(r#"blocks = ["cpuu"]"#).unwrap();
        assert_eq!(c.blocks, ["cpuu"]);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(toml::from_str::<Config>("blocsk = []").is_err());
    }

    #[test]
    fn every_block_is_full_by_default() {
        let c: Config = toml::from_str("").unwrap();
        assert!(!c.options("cpu").compact);
    }

    #[test]
    fn the_global_flag_reaches_blocks_without_a_table() {
        let c: Config = toml::from_str("compact = true").unwrap();
        assert!(c.options("cpu").compact);
    }

    #[test]
    fn a_block_table_overrides_the_global_flag_both_ways() {
        let c: Config = toml::from_str("compact = true\n[block.cpu]\ncompact = false\n").unwrap();
        assert!(!c.options("cpu").compact);
        assert!(c.options("memory").compact);

        let c: Config = toml::from_str("[block.cpu]\ncompact = true\n").unwrap();
        assert!(c.options("cpu").compact);
        assert!(!c.options("memory").compact);
    }

    #[test]
    fn a_table_without_compact_falls_back_to_the_global_flag() {
        let c: Config = toml::from_str("compact = true\n[block.cpu]\n").unwrap();
        assert!(c.options("cpu").compact);
    }

    #[test]
    fn disk_target_defaults_to_none_and_the_block_fills_it_in() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.options("disk").target, None);
    }

    #[test]
    fn a_disk_table_can_set_a_target() {
        let c: Config = toml::from_str("[block.disk]\ntarget = \"/home\"\n").unwrap();
        assert_eq!(c.options("disk").target.as_deref(), Some("/home"));
        assert_eq!(c.options("cpu").target, None);
    }

    #[test]
    fn a_table_for_an_unlisted_block_still_parses() {
        let c: Config =
            toml::from_str("blocks = [\"clock\"]\n[block.cpu]\ncompact = true\n").unwrap();
        assert_eq!(c.blocks, ["clock"]);
        assert!(c.options("cpu").compact);
    }

    #[test]
    fn unknown_keys_inside_a_block_table_are_rejected() {
        assert!(toml::from_str::<Config>("[block.cpu]\ncompcat = true\n").is_err());
    }

    #[test]
    fn a_block_table_binds_a_command_per_button() {
        let c: Config = toml::from_str(
            "[block.pulse.click]\nleft = \"pactl set-sink-mute @DEFAULT_SINK@ toggle\"\n",
        )
        .unwrap();
        assert_eq!(
            c.click_command("pulse", Button::Left),
            Some("pactl set-sink-mute @DEFAULT_SINK@ toggle")
        );
        assert_eq!(c.click_command("pulse", Button::Right), None);
        assert_eq!(c.click_command("cpu", Button::Left), None);
    }

    #[test]
    fn config_and_cli_accept_the_same_buttons() {
        assert!(toml::from_str::<Config>("[block.pulse.click]\nmiddle = \"x\"\n").is_err());
        assert_eq!("right".parse::<Button>().unwrap(), Button::Right);
        assert!("middle".parse::<Button>().is_err());
    }

    #[test]
    fn defaults_cover_every_known_block() {
        assert_eq!(default_blocks(), crate::block::ALL);
    }
}
