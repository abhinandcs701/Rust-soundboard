// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;

use audio::{
    decode_file, expand_paths, list_output_devices, Clip, ClipSource, Output, AUDIO_EXTENSIONS,
};
use config::{config_path, load_config, save_config, Config, Pad, PlayMode};
use eframe::egui::{self, Align2, Color32, FontId, Key, RichText, Sense, Stroke, Vec2};
use rodio::Sink;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Keys that can be assigned to a pad. The label is what is saved in the config file.
const HOTKEYS: &[(&str, Key)] = &[
    ("1", Key::Num1),
    ("2", Key::Num2),
    ("3", Key::Num3),
    ("4", Key::Num4),
    ("5", Key::Num5),
    ("6", Key::Num6),
    ("7", Key::Num7),
    ("8", Key::Num8),
    ("9", Key::Num9),
    ("0", Key::Num0),
    ("A", Key::A),
    ("B", Key::B),
    ("C", Key::C),
    ("D", Key::D),
    ("E", Key::E),
    ("F", Key::F),
    ("G", Key::G),
    ("H", Key::H),
    ("I", Key::I),
    ("J", Key::J),
    ("K", Key::K),
    ("L", Key::L),
    ("M", Key::M),
    ("N", Key::N),
    ("O", Key::O),
    ("P", Key::P),
    ("Q", Key::Q),
    ("R", Key::R),
    ("S", Key::S),
    ("T", Key::T),
    ("U", Key::U),
    ("V", Key::V),
    ("W", Key::W),
    ("X", Key::X),
    ("Y", Key::Y),
    ("Z", Key::Z),
    ("F1", Key::F1),
    ("F2", Key::F2),
    ("F3", Key::F3),
    ("F4", Key::F4),
    ("F5", Key::F5),
    ("F6", Key::F6),
    ("F7", Key::F7),
    ("F8", Key::F8),
    ("F9", Key::F9),
    ("F10", Key::F10),
    ("F11", Key::F11),
    ("F12", Key::F12),
];

fn hotkey_to_key(label: &str) -> Option<Key> {
    HOTKEYS.iter().find(|(l, _)| *l == label).map(|(_, k)| *k)
}

const PALETTE: [Color32; 10] = [
    Color32::from_rgb(52, 101, 164),
    Color32::from_rgb(46, 125, 99),
    Color32::from_rgb(150, 82, 160),
    Color32::from_rgb(180, 100, 50),
    Color32::from_rgb(160, 60, 80),
    Color32::from_rgb(70, 120, 150),
    Color32::from_rgb(120, 130, 50),
    Color32::from_rgb(90, 90, 170),
    Color32::from_rgb(40, 120, 130),
    Color32::from_rgb(150, 110, 40),
];

fn lighten(c: Color32, amount: f32) -> Color32 {
    let mix = |v: u8| (v as f32 + (255.0 - v as f32) * amount).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(c.r()), mix(c.g()), mix(c.b()))
}

fn format_duration(d: Duration) -> String {
    let secs = d.as_secs_f32();
    if secs < 10.0 {
        format!("{secs:.1}s")
    } else {
        let total = secs.round() as u64;
        format!("{}:{:02}", total / 60, total % 60)
    }
}

fn mode_label(mode: PlayMode) -> &'static str {
    match mode {
        PlayMode::Overlap => "Play another copy on top",
        PlayMode::Restart => "Restart from the beginning",
        PlayMode::Toggle => "Stop the sound",
    }
}

enum LoadState {
    Loading,
    Ready(Arc<Clip>),
    Failed(String),
}

/// Decodes sound files on a background thread so the window never freezes.
struct Loader {
    jobs: mpsc::Sender<(u64, PathBuf)>,
    results: mpsc::Receiver<(u64, Result<Arc<Clip>, String>)>,
}

impl Loader {
    fn start(ctx: egui::Context) -> Loader {
        let (jobs_tx, jobs_rx) = mpsc::channel::<(u64, PathBuf)>();
        let (results_tx, results_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("sound-loader".to_string())
            .spawn(move || {
                for (id, path) in jobs_rx {
                    // A broken file must never take the loader down with it.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        decode_file(&path)
                    }))
                    .unwrap_or_else(|_| Err("the audio decoder crashed on this file".to_string()))
                    .map(Arc::new);
                    if results_tx.send((id, result)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("could not start the sound loader thread");
        Loader {
            jobs: jobs_tx,
            results: results_rx,
        }
    }
}

struct Voice {
    pad_id: u64,
    sink: Sink,
}

enum Action {
    Play(u64),
    Stop(u64),
    Remove(u64),
    Move(u64, i32),
    Reload(u64),
    ChangeFile(u64),
    SetHotkey(u64, Option<String>),
}

struct SoundboardApp {
    cfg: Config,
    cfg_path: PathBuf,
    clips: HashMap<u64, LoadState>,
    loader: Loader,
    output: Option<Output>,
    devices: Vec<String>,
    voices: Vec<Voice>,
    status: String,
    status_is_error: bool,
    dirty: bool,
}

impl SoundboardApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let cfg_path = config_path();
        let (cfg, warning) = load_config(&cfg_path);
        let mut app = SoundboardApp {
            cfg,
            cfg_path,
            clips: HashMap::new(),
            loader: Loader::start(cc.egui_ctx.clone()),
            output: None,
            devices: Vec::new(),
            voices: Vec::new(),
            status: "Ready".to_string(),
            status_is_error: false,
            dirty: false,
        };
        app.connect_output();
        app.devices = list_output_devices();
        let jobs: Vec<(u64, PathBuf)> = app
            .cfg
            .pads
            .iter()
            .map(|p| (p.id, p.path.clone()))
            .collect();
        for (id, path) in jobs {
            app.request_load(id, path);
        }
        if let Some(warning) = warning {
            app.set_status(warning, true);
        }
        app
    }

    fn set_status(&mut self, text: impl Into<String>, is_error: bool) {
        self.status = text.into();
        self.status_is_error = is_error;
    }

    fn request_load(&mut self, id: u64, path: PathBuf) {
        self.clips.insert(id, LoadState::Loading);
        if self.loader.jobs.send((id, path)).is_err() {
            self.clips
                .insert(id, LoadState::Failed("the sound loader stopped".to_string()));
        }
    }

    /// (Re)opens the selected output device. Anything still playing is cut off.
    fn connect_output(&mut self) {
        self.voices.clear();
        self.output = None; // release the old device before opening a new one
        match Output::open(self.cfg.output_device.clone()) {
            Ok(out) => {
                if let Some(wanted) = &self.cfg.output_device {
                    if *wanted != out.device_name {
                        let msg = format!(
                            "Output device \"{wanted}\" was not found, using \"{}\" instead",
                            out.device_name
                        );
                        self.set_status(msg, true);
                    }
                }
                self.output = Some(out);
            }
            Err(e) => self.set_status(format!("Audio output unavailable: {e}"), true),
        }
    }

    fn poll_loader(&mut self) {
        while let Ok((id, result)) = self.loader.results.try_recv() {
            let Some(name) = self
                .cfg
                .pads
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.clone())
            else {
                continue; // the pad was removed while its sound was loading
            };
            match result {
                Ok(clip) => {
                    self.clips.insert(id, LoadState::Ready(clip));
                }
                Err(e) => {
                    self.set_status(format!("Could not load \"{name}\": {e}"), true);
                    self.clips.insert(id, LoadState::Failed(e));
                }
            }
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let (files, skipped) = expand_paths(paths);
        let count = files.len();
        for path in files {
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Sound".to_string());
            let id = self.cfg.next_id;
            self.cfg.next_id += 1;
            self.cfg.pads.push(Pad {
                id,
                name,
                path: path.clone(),
                volume: 1.0,
                looping: false,
                mode: PlayMode::default(),
                hotkey: None,
            });
            self.request_load(id, path);
        }
        if count > 0 {
            self.dirty = true;
        }
        let message = match (count, skipped) {
            (0, 0) => return,
            (0, s) => format!(
                "Nothing added: {s} item(s) are not supported audio files (wav, mp3, ogg, flac, m4a, aac)"
            ),
            (c, 0) => format!("Added {c} sound{}", if c == 1 { "" } else { "s" }),
            (c, s) => format!("Added {c} sound(s); skipped {s} unsupported item(s)"),
        };
        self.set_status(message, count == 0);
    }

    fn play(&mut self, id: u64) {
        let Some(pad) = self.cfg.pads.iter().find(|p| p.id == id) else {
            return;
        };
        let (name, volume, looping, mode) = (pad.name.clone(), pad.volume, pad.looping, pad.mode);
        let clip = match self.clips.get(&id) {
            Some(LoadState::Ready(clip)) => clip.clone(),
            Some(LoadState::Loading) => {
                self.set_status(format!("\"{name}\" is still loading..."), false);
                return;
            }
            Some(LoadState::Failed(e)) => {
                let message = format!("\"{name}\" cannot be played: {e}");
                self.set_status(message, true);
                return;
            }
            None => return,
        };

        let already_playing = self.voices.iter().any(|v| v.pad_id == id);
        match mode {
            PlayMode::Toggle if already_playing => {
                self.stop_pad(id);
                return;
            }
            PlayMode::Restart => self.stop_pad(id),
            _ => {}
        }

        let Some(output) = &self.output else {
            self.set_status(
                "No audio output is open. Pick a device and press \"Reconnect\".",
                true,
            );
            return;
        };
        match Sink::try_new(&output.handle) {
            Ok(sink) => {
                sink.set_volume((self.cfg.master_volume * volume).clamp(0.0, 4.0));
                sink.append(ClipSource::new(clip, looping));
                self.voices.push(Voice { pad_id: id, sink });
            }
            Err(e) => self.set_status(format!("Playback failed: {e}"), true),
        }
    }

    fn stop_pad(&mut self, id: u64) {
        self.voices.retain(|v| {
            if v.pad_id == id {
                v.sink.stop();
                false
            } else {
                true
            }
        });
    }

    fn stop_all(&mut self) {
        for voice in &self.voices {
            voice.sink.stop();
        }
        self.voices.clear();
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
    }

    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        // Don't fire sounds while the user is typing a name.
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed: Vec<Key> = ctx.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return Vec::new();
            }
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        ..
                    } => Some(*key),
                    _ => None,
                })
                .collect()
        });
        for key in pressed {
            if key == Key::Escape {
                self.stop_all();
                continue;
            }
            let ids: Vec<u64> = self
                .cfg
                .pads
                .iter()
                .filter(|p| p.hotkey.as_deref().and_then(hotkey_to_key) == Some(key))
                .map(|p| p.id)
                .collect();
            for id in ids {
                self.play(id);
            }
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::Play(id) => self.play(id),
            Action::Stop(id) => self.stop_pad(id),
            Action::Remove(id) => {
                self.stop_pad(id);
                self.cfg.pads.retain(|p| p.id != id);
                self.clips.remove(&id);
                self.dirty = true;
            }
            Action::Move(id, delta) => {
                if let Some(index) = self.cfg.pads.iter().position(|p| p.id == id) {
                    let target = index as i64 + delta as i64;
                    if target >= 0 && (target as usize) < self.cfg.pads.len() {
                        self.cfg.pads.swap(index, target as usize);
                        self.dirty = true;
                    }
                }
            }
            Action::Reload(id) => {
                if let Some(path) = self.cfg.pads.iter().find(|p| p.id == id).map(|p| p.path.clone())
                {
                    self.request_load(id, path);
                }
            }
            Action::ChangeFile(id) => {
                let picked = rfd::FileDialog::new()
                    .set_title("Choose a sound file")
                    .add_filter("Audio files", AUDIO_EXTENSIONS)
                    .pick_file();
                if let Some(path) = picked {
                    if let Some(pad) = self.cfg.pads.iter_mut().find(|p| p.id == id) {
                        pad.path = path.clone();
                        self.dirty = true;
                        self.request_load(id, path);
                    }
                }
            }
            Action::SetHotkey(id, key) => {
                if let Some(key) = &key {
                    // A key can only trigger one pad: take it away from any other pad.
                    for pad in self.cfg.pads.iter_mut() {
                        if pad.hotkey.as_ref() == Some(key) {
                            pad.hotkey = None;
                        }
                    }
                }
                if let Some(pad) = self.cfg.pads.iter_mut().find(|p| p.id == id) {
                    pad.hotkey = key;
                }
                self.dirty = true;
            }
        }
    }
}

fn draw_pad(
    ui: &mut egui::Ui,
    pad: &mut Pad,
    state: Option<&LoadState>,
    playing: bool,
    size: f32,
    actions: &mut Vec<Action>,
    edited: &mut bool,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();

    let base = PALETTE[(pad.id as usize) % PALETTE.len()];
    let fill = match state {
        Some(LoadState::Ready(_)) => {
            if playing {
                lighten(base, 0.45)
            } else if hovered {
                lighten(base, 0.15)
            } else {
                base
            }
        }
        Some(LoadState::Failed(_)) => Color32::from_rgb(96, 44, 44),
        _ => Color32::from_gray(58),
    };

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10.0, fill);
    if playing {
        painter.rect_stroke(rect.shrink(1.5), 10.0, Stroke::new(3.0, Color32::WHITE));
    }

    let mut title = egui::text::LayoutJob::simple(
        pad.name.clone(),
        FontId::proportional(15.0),
        Color32::WHITE,
        rect.width() - 16.0,
    );
    title.wrap.max_rows = 3;
    let galley = ui.fonts(|fonts| fonts.layout_job(title));
    painter.galley(rect.left_top() + Vec2::new(8.0, 8.0), galley, Color32::WHITE);

    let mut info: Vec<String> = Vec::new();
    if let Some(key) = &pad.hotkey {
        info.push(format!("[{key}]"));
    }
    match state {
        Some(LoadState::Ready(clip)) => info.push(format_duration(clip.duration())),
        Some(LoadState::Failed(_)) => info.push("error".to_string()),
        _ => info.push("loading".to_string()),
    }
    if pad.looping {
        info.push("loop".to_string());
    }
    painter.text(
        rect.left_bottom() + Vec2::new(8.0, -8.0),
        Align2::LEFT_BOTTOM,
        info.join("  "),
        FontId::proportional(12.0),
        Color32::from_white_alpha(200),
    );

    // Trigger on mouse-down rather than mouse-up so the sound starts immediately.
    if hovered && ui.input(|i| i.pointer.primary_pressed()) {
        actions.push(Action::Play(pad.id));
    }

    let tip = match state {
        Some(LoadState::Failed(e)) => format!(
            "{}\n\n{e}\n\nRight-click for options",
            pad.path.display()
        ),
        _ => format!("{}\n\nRight-click for options", pad.path.display()),
    };
    let response = response.on_hover_text(tip);

    response.context_menu(|ui| {
        ui.set_min_width(250.0);
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui
                .add(egui::TextEdit::singleline(&mut pad.name).desired_width(180.0))
                .changed()
            {
                *edited = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Volume");
            let slider = egui::Slider::new(&mut pad.volume, 0.0..=2.0)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .custom_parser(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|v| v / 100.0)
                });
            if ui.add(slider).changed() {
                *edited = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("When pressed again");
            egui::ComboBox::from_id_salt(("mode", pad.id))
                .selected_text(mode_label(pad.mode))
                .show_ui(ui, |ui| {
                    for mode in [PlayMode::Overlap, PlayMode::Restart, PlayMode::Toggle] {
                        if ui
                            .selectable_value(&mut pad.mode, mode, mode_label(mode))
                            .changed()
                        {
                            *edited = true;
                        }
                    }
                });
        });
        if ui.checkbox(&mut pad.looping, "Loop until stopped").changed() {
            *edited = true;
        }
        ui.horizontal(|ui| {
            ui.label("Hotkey");
            let current = pad.hotkey.clone();
            egui::ComboBox::from_id_salt(("hotkey", pad.id))
                .selected_text(current.clone().unwrap_or_else(|| "None".to_string()))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_none(), "None").clicked() {
                        actions.push(Action::SetHotkey(pad.id, None));
                    }
                    for (label, _) in HOTKEYS {
                        let selected = current.as_deref() == Some(*label);
                        if ui.selectable_label(selected, *label).clicked() {
                            actions.push(Action::SetHotkey(pad.id, Some(label.to_string())));
                        }
                    }
                });
        });
        ui.separator();
        if ui.button("Stop this sound").clicked() {
            actions.push(Action::Stop(pad.id));
            ui.close_menu();
        }
        if ui.button("Move left").clicked() {
            actions.push(Action::Move(pad.id, -1));
            ui.close_menu();
        }
        if ui.button("Move right").clicked() {
            actions.push(Action::Move(pad.id, 1));
            ui.close_menu();
        }
        if ui.button("Reload file").clicked() {
            actions.push(Action::Reload(pad.id));
            ui.close_menu();
        }
        if ui.button("Change file...").clicked() {
            actions.push(Action::ChangeFile(pad.id));
            ui.close_menu();
        }
        ui.separator();
        if ui
            .button(RichText::new("Remove from board").color(Color32::from_rgb(255, 120, 120)))
            .clicked()
        {
            actions.push(Action::Remove(pad.id));
            ui.close_menu();
        }
    });
}

impl eframe::App for SoundboardApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_loader();
        self.voices.retain(|v| !v.sink.empty());
        self.handle_dropped_files(ctx);
        self.handle_hotkeys(ctx);

        let mut actions: Vec<Action> = Vec::new();
        let mut add_clicked = false;
        let mut stop_all_clicked = false;
        let mut reconnect = false;
        let mut device_choice: Option<Option<String>> = None;
        let mut edited = false;
        let playing_ids: HashSet<u64> = self.voices.iter().map(|v| v.pad_id).collect();
        let pad_size_for_grid = self.cfg.pad_size;

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::Button::new("Add sounds...").min_size(Vec2::new(110.0, 28.0)))
                    .clicked()
                {
                    add_clicked = true;
                }
                if ui
                    .add(egui::Button::new("Stop all").min_size(Vec2::new(80.0, 28.0)))
                    .on_hover_text("Shortcut: Esc")
                    .clicked()
                {
                    stop_all_clicked = true;
                }
                ui.separator();
                ui.label("Master volume");
                let master = egui::Slider::new(&mut self.cfg.master_volume, 0.0..=1.0)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                    .custom_parser(|s| {
                        s.trim()
                            .trim_end_matches('%')
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .map(|v| v / 100.0)
                    });
                if ui.add(master).changed() {
                    edited = true;
                }
                ui.separator();
                ui.label("Pad size");
                if ui
                    .add(egui::Slider::new(&mut self.cfg.pad_size, 90.0..=220.0).show_value(false))
                    .changed()
                {
                    edited = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Output device");
                let selected_text = self
                    .cfg
                    .output_device
                    .clone()
                    .unwrap_or_else(|| "System default".to_string());
                egui::ComboBox::from_id_salt("output_device")
                    .width(320.0)
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.cfg.output_device.is_none(), "System default")
                            .clicked()
                        {
                            device_choice = Some(None);
                        }
                        for name in &self.devices {
                            let selected = self.cfg.output_device.as_deref() == Some(name.as_str());
                            if ui.selectable_label(selected, name).clicked() {
                                device_choice = Some(Some(name.clone()));
                            }
                        }
                    });
                if ui
                    .button("Reconnect")
                    .on_hover_text("Re-scan devices and reopen the selected output")
                    .clicked()
                {
                    reconnect = true;
                }
            });
            ui.add_space(6.0);
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                let color = if self.status_is_error {
                    Color32::from_rgb(255, 130, 130)
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.label(RichText::new(&self.status).color(color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let device = self
                        .output
                        .as_ref()
                        .map(|o| o.device_name.as_str())
                        .unwrap_or("no audio output");
                    ui.label(
                        RichText::new(format!("{device}  |  {} playing", self.voices.len()))
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });
            ui.add_space(3.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.cfg.pads.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new(
                            "No sounds yet\n\nClick \"Add sounds...\" or drag audio files into this window.",
                        )
                        .size(18.0)
                        .weak(),
                    );
                });
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for pad in self.cfg.pads.iter_mut() {
                            let state = self.clips.get(&pad.id);
                            let playing = playing_ids.contains(&pad.id);
                            draw_pad(
                                ui,
                                pad,
                                state,
                                playing,
                                pad_size_for_grid,
                                &mut actions,
                                &mut edited,
                            );
                        }
                    });
                });
        });

        // Drag-and-drop hint.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            let screen = ctx.screen_rect();
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(190));
            painter.text(
                screen.center(),
                Align2::CENTER_CENTER,
                "Drop audio files or folders to add them",
                FontId::proportional(28.0),
                Color32::WHITE,
            );
        }

        // Apply whatever the user did this frame.
        if edited {
            self.dirty = true;
        }
        if stop_all_clicked {
            self.stop_all();
        }
        if let Some(choice) = device_choice {
            if choice != self.cfg.output_device {
                self.cfg.output_device = choice;
                self.dirty = true;
                self.connect_output();
            }
        }
        if reconnect {
            self.devices = list_output_devices();
            self.connect_output();
            if self.output.is_some() && !self.status_is_error {
                self.set_status("Audio output reconnected", false);
            }
        }
        for action in actions {
            self.apply(action);
        }
        if add_clicked {
            let picked = rfd::FileDialog::new()
                .set_title("Add sounds")
                .add_filter("Audio files", AUDIO_EXTENSIONS)
                .pick_files();
            if let Some(files) = picked {
                self.add_files(files);
            }
        }

        // Keep playing sounds at the right loudness while sliders move.
        let master = self.cfg.master_volume;
        for voice in &self.voices {
            if let Some(pad) = self.cfg.pads.iter().find(|p| p.id == voice.pad_id) {
                voice.sink.set_volume((master * pad.volume).clamp(0.0, 4.0));
            }
        }

        // Save once a drag has finished (or immediately for non-drag edits).
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.dirty = false;
            if let Err(e) = save_config(&self.cfg_path, &self.cfg) {
                self.set_status(format!("Could not save the board: {e}"), true);
            }
        }

        // egui only redraws on input, so keep ticking while sounds play so the
        // "playing" highlight clears as soon as a sound ends.
        if !self.voices.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn main() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rust Soundboard")
            .with_inner_size([920.0, 640.0])
            .with_min_inner_size([560.0, 360.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Rust Soundboard",
        options,
        Box::new(|cc| Ok(Box::new(SoundboardApp::new(cc)))),
    );
    if let Err(e) = result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Rust Soundboard")
            .set_description(format!("The app could not start:\n\n{e}"))
            .show();
    }
}
