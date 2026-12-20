//! The saved soundboard layout (pads, volumes, output device) and how it is stored on disk.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// What happens when a pad is triggered while it is already playing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// Start another copy on top of the ones already playing.
    #[default]
    Overlap,
    /// Cut the previous copy and start again from the beginning.
    Restart,
    /// A second trigger stops the sound instead of starting another one.
    Toggle,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Pad {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub looping: bool,
    #[serde(default)]
    pub mode: PlayMode,
    #[serde(default)]
    pub hotkey: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub pads: Vec<Pad>,
    pub master_volume: f32,
    /// `None` means "use the system default output device".
    pub output_device: Option<String>,
    pub pad_size: f32,
    pub next_id: u64,
}

fn one() -> f32 {
    1.0
}

impl Default for Config {
    fn default() -> Self {
        Config {
            pads: Vec::new(),
            master_volume: 0.8,
            output_device: None,
            pad_size: 130.0,
            next_id: 1,
        }
    }
}

fn clean(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

impl Config {
    /// Repairs anything odd in a hand-edited or older file: duplicate ids,
    /// out-of-range volumes, duplicate hotkeys.
    pub fn sanitize(&mut self) {
        self.master_volume = clean(self.master_volume, 0.0, 1.0, 0.8);
        self.pad_size = clean(self.pad_size, 90.0, 220.0, 130.0);

        let mut next = self.next_id.max(1);
        if let Some(max) = self.pads.iter().map(|p| p.id).max() {
            next = next.max(max.saturating_add(1));
        }
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        for pad in &mut self.pads {
            if pad.id == 0 || !seen_ids.insert(pad.id) {
                pad.id = next;
                next += 1;
                seen_ids.insert(pad.id);
            }
            pad.volume = clean(pad.volume, 0.0, 2.0, 1.0);
            if let Some(key) = &pad.hotkey {
                if !seen_keys.insert(key.clone()) {
                    pad.hotkey = None;
                }
            }
        }
        self.next_id = next;
    }
}

/// `%APPDATA%\RustSoundboard` on Windows (falls back to sensible places elsewhere).
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("RustSoundboard")
}

pub fn config_path() -> PathBuf {
    config_dir().join("board.json")
}

/// Loads the board. A missing file is normal (first run). A damaged file is
/// moved aside to `board.json.bad` so nothing is silently lost, and a warning
/// is returned alongside an empty board.
pub fn load_config(path: &Path) -> (Config, Option<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Config::default(), None),
        Err(e) => {
            return (
                Config::default(),
                Some(format!("Could not read saved board: {e}")),
            )
        }
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(mut cfg) => {
            cfg.sanitize();
            (cfg, None)
        }
        Err(e) => {
            let backup = path.with_extension("json.bad");
            let moved = fs::rename(path, &backup).is_ok();
            let note = if moved {
                format!("Saved board was damaged ({e}); a copy was kept as {}", backup.display())
            } else {
                format!("Saved board was damaged and could not be read: {e}")
            };
            (Config::default(), Some(note))
        }
    }
}

/// Writes to a temporary file first and then swaps it in, so a crash or
/// power cut can never leave a half-written board behind.
pub fn save_config(path: &Path, cfg: &Config) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}
