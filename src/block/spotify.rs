use std::time::Duration;

use dbus::arg::{PropMap, RefArg};
use dbus::blocking::Connection;
use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;

const BUS_NAME: &str = "org.mpris.MediaPlayer2.spotify";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const TIMEOUT: Duration = Duration::from_millis(500);

/// Characters of track text before it is cut off with "…".
const FULL_WIDTH: usize = 40;
const COMPACT_WIDTH: usize = 20;

#[derive(Debug)]
struct Track {
    playing: bool,
    artist: String,
    title: String,
}

/// Reads Spotify's MPRIS interface on the session bus.
pub struct Spotify {
    conn: Connection,
}

impl Spotify {
    pub fn new() -> Result<Self, anyhow::Error> {
        Ok(Self {
            conn: Connection::new_session()?,
        })
    }

    /// `None` while Spotify isn't running (the bus answers `ServiceUnknown`) or has no track.
    fn track(&self) -> Option<Track> {
        let proxy = self.conn.with_proxy(BUS_NAME, OBJECT_PATH, TIMEOUT);
        let playing = match proxy.get::<String>(PLAYER, "PlaybackStatus").ok()?.as_str() {
            "Playing" => true,
            "Paused" => false,
            _ => return None,
        };
        let metadata: PropMap = proxy.get(PLAYER, "Metadata").ok()?;

        let title = metadata.get("xesam:title")?.as_str()?.trim().to_owned();
        if title.is_empty() {
            return None;
        }
        // xesam:artist is a list of names
        let artist = metadata
            .get("xesam:artist")
            .and_then(|v| v.0.as_iter())
            .map(|names| {
                names
                    .filter_map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();

        Some(Track {
            playing,
            artist,
            title,
        })
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

fn render(t: &Track, compact: bool) -> String {
    let icon = if t.playing { "🎵" } else { "⏸️" };
    let text = if compact {
        truncate(&t.title, COMPACT_WIDTH)
    } else if t.artist.is_empty() {
        truncate(&t.title, FULL_WIDTH)
    } else {
        truncate(&format!("{} - {}", t.artist, t.title), FULL_WIDTH)
    };
    format!("{icon} {text}")
}

impl super::Block for Spotify {
    fn run(&mut self, opts: &super::Options) -> Result<Option<String>, anyhow::Error> {
        Ok(self.track().map(|t| render(&t, opts.compact)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Track, render, truncate};

    fn track(playing: bool, artist: &str, title: &str) -> Track {
        Track {
            playing,
            artist: artist.to_owned(),
            title: title.to_owned(),
        }
    }

    #[test]
    fn full_shows_artist_and_title() {
        let t = track(true, "Daft Punk", "One More Time");
        assert_eq!(render(&t, false), "🎵 Daft Punk - One More Time");
    }

    #[test]
    fn compact_shows_only_the_title() {
        let t = track(true, "Daft Punk", "One More Time");
        assert_eq!(render(&t, true), "🎵 One More Time");
    }

    #[test]
    fn pause_swaps_the_icon() {
        let t = track(false, "Daft Punk", "One More Time");
        assert_eq!(render(&t, false), "⏸️ Daft Punk - One More Time");
    }

    #[test]
    fn a_missing_artist_leaves_no_dangling_dash() {
        let t = track(true, "", "Some Podcast Episode");
        assert_eq!(render(&t, false), "🎵 Some Podcast Episode");
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        assert_eq!(truncate("Björk", 5), "Björk");
        assert_eq!(truncate("Björk Guðmundsdóttir", 6), "Björk…");
        assert_eq!(truncate("ab cd", 4), "ab…");
    }
}
