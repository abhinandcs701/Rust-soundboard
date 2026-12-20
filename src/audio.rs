//! Decoding sound files into memory, playing them, and talking to the sound card.

use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait},
};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Source};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

/// File extensions offered in the "Add sounds" dialog and accepted when dropping files.
pub const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac"];

/// Longest clip kept in memory once decoded. Soundboard clips are short; this
/// only exists so that dropping a 3-hour podcast cannot eat all of the RAM.
pub const MAX_CLIP_SECONDS: usize = 10 * 60;

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

/// Turns a mixed list of files and folders into a list of supported audio files
/// (folders are searched one level deep). Also returns how many items were skipped.
pub fn expand_paths(paths: Vec<PathBuf>) -> (Vec<PathBuf>, usize) {
    let mut files = Vec::new();
    let mut skipped = 0;
    for path in paths {
        if path.is_dir() {
            let mut inside: Vec<PathBuf> = match fs::read_dir(&path) {
                Ok(entries) => entries.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
                Err(_) => Vec::new(),
            };
            inside.sort();
            for item in inside {
                if item.is_file() && is_supported(&item) {
                    files.push(item);
                }
            }
        } else if path.is_file() && is_supported(&path) {
            files.push(path);
        } else {
            skipped += 1;
        }
    }
    (files, skipped)
}

/// A fully decoded sound, kept in memory so that triggering it is instant.
pub struct Clip {
    pub samples: Vec<i16>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Clip {
    pub fn duration(&self) -> Duration {
        let frames = self.samples.len() as f64 / self.channels.max(1) as f64;
        Duration::from_secs_f64(frames / self.sample_rate.max(1) as f64)
    }
}

pub fn decode_file(path: &Path) -> Result<Clip, String> {
    let file = File::open(path).map_err(|e| format!("cannot open the file ({e})"))?;
    let decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("not a supported or readable audio file ({e})"))?;
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    if channels == 0 || sample_rate == 0 {
        return Err("the file reports an invalid audio format".to_string());
    }
    let max_samples = MAX_CLIP_SECONDS * sample_rate as usize * channels as usize;
    let mut samples: Vec<i16> = Vec::new();
    for sample in decoder {
        if samples.len() >= max_samples {
            return Err(format!(
                "the sound is longer than {} minutes, which is too long for a soundboard pad",
                MAX_CLIP_SECONDS / 60
            ));
        }
        samples.push(sample);
    }
    // Keep whole frames only, so looping can never swap the left and right channels.
    let extra = samples.len() % channels as usize;
    samples.truncate(samples.len() - extra);
    if samples.is_empty() {
        return Err("the file contains no audio".to_string());
    }
    samples.shrink_to_fit();
    Ok(Clip {
        samples,
        channels,
        sample_rate,
    })
}

/// Plays a [`Clip`] from memory without copying it, so any number of copies
/// of a pad can sound at once while sharing a single buffer.
#[derive(Clone)]
pub struct ClipSource {
    clip: Arc<Clip>,
    pos: usize,
    looping: bool,
}

impl ClipSource {
    pub fn new(clip: Arc<Clip>, looping: bool) -> Self {
        ClipSource {
            clip,
            pos: 0,
            looping,
        }
    }
}

impl Iterator for ClipSource {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if self.pos >= self.clip.samples.len() {
            if self.looping && !self.clip.samples.is_empty() {
                self.pos = 0;
            } else {
                return None;
            }
        }
        let sample = self.clip.samples[self.pos];
        self.pos += 1;
        Some(sample)
    }
}

impl Source for ClipSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.clip.channels
    }

    fn sample_rate(&self) -> u32 {
        self.clip.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        if self.looping {
            None
        } else {
            Some(self.clip.duration())
        }
    }
}

/// An open connection to one audio output device.
///
/// The device stream lives on its own small thread. That keeps all of the
/// Windows audio (COM) setup away from the thread that runs the window, and
/// it is why this type can simply be dropped to release the device.
pub struct Output {
    pub handle: OutputStreamHandle,
    pub device_name: String,
    _shutdown: mpsc::Sender<()>,
}

impl Output {
    /// Opens the named device, or the system default when `wanted` is `None`
    /// or the named device can no longer be found (check `device_name`).
    pub fn open(wanted: Option<String>) -> Result<Output, String> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("audio-output".to_string())
            .spawn(move || match open_stream(wanted.as_deref()) {
                Ok((stream, handle, name)) => {
                    let _ = ready_tx.send(Ok((handle, name)));
                    // Park here, keeping the stream alive, until the Output is dropped.
                    let _ = shutdown_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|e| format!("could not start the audio thread ({e})"))?;

        match ready_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok((handle, device_name))) => Ok(Output {
                handle,
                device_name,
                _shutdown: shutdown_tx,
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("the audio device did not respond".to_string()),
        }
    }
}

fn open_stream(wanted: Option<&str>) -> Result<(OutputStream, OutputStreamHandle, String), String> {
    let host = cpal::default_host();
    if let Some(wanted) = wanted {
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                if device.name().ok().as_deref() == Some(wanted) {
                    let (stream, handle) = OutputStream::try_from_device(&device)
                        .map_err(|e| format!("could not open \"{wanted}\" ({e})"))?;
                    return Ok((stream, handle, wanted.to_string()));
                }
            }
        }
    }
    let name = host
        .default_output_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_else(|| "System default".to_string());
    let (stream, handle) =
        OutputStream::try_default().map_err(|e| format!("no usable audio output ({e})"))?;
    Ok((stream, handle, name))
}

/// Names of all output devices (speakers, headphones, virtual cables...).
pub fn list_output_devices() -> Vec<String> {
    let listing = thread::spawn(|| {
        let host = cpal::default_host();
        let mut names: Vec<String> = Vec::new();
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                if let Ok(name) = device.name() {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        names
    });
    listing.join().unwrap_or_default()
}
