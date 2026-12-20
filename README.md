[README.md](https://github.com/user-attachments/files/36617282/README.md)[Uploading README# Rust Soundboard

A fast, simple desktop soundboard for Windows, written in Rust. Load your own sound clips onto
colour-coded pads, trigger them with the mouse or a hotkey, layer several at once, and send them to
any output device - including into Discord, Zoom, Teams or OBS calls via a virtual audio cable.

Built with [egui/eframe](https://github.com/emilk/egui) (interface) and [rodio](https://github.com/RustAudio/rodio) (audio).

## Features
- Add sounds with a file dialog, or drag and drop files and folders into the window
- Formats: wav, mp3, ogg, flac, m4a, aac
- Click a pad to play instantly (triggers on mouse-down); sounds are decoded into memory for low latency
- Play many sounds at the same time
- Per pad: rename, volume (0-200%), loop, hotkey, behaviour when pressed again (layer / restart / stop)
- Reorder pads, reload a file, change a pad's file, remove a pad
- Master volume, adjustable pad size, `Stop all` button and `Esc` key
- Choose the output device (speakers, headphones, virtual cable) and reconnect if a device changes
- Board is saved automatically; a damaged save file is kept as `board.json.bad` instead of being lost
- Missing or broken files show as red "error" pads; they never crash the app

## Requirements
- Windows 10 or 11 (64-bit) and a graphics driver with OpenGL (any normal PC)
- Nothing to install: run `RustSoundboard.exe`

Windows may show a SmartScreen warning because the file is not code-signed: click *More info*, then *Run anyway*.

## Quick start
1. Run `RustSoundboard.exe`.
2. Click **Add sounds...** (or drag audio files into the window).
3. Click a pad to play it. Right-click a pad for its settings.
4. Pick your **Output device** at the top if you do not want the system default.

| Action | How |
| --- | --- |
| Play | Click a pad, or press its hotkey |
| Stop everything | `Stop all` button or `Esc` |
| Pad settings | Right-click a pad |
| Assign a hotkey | Right-click, then Hotkey (keys 0-9, A-Z, F1-F12) |
| Resize pads | `Pad size` slider |

Notes:
- Hotkeys work while the soundboard window is focused (not system-wide).
- Pads point at your original files. If you move or delete a file, the pad shows "error"; use *Change file...*.
- Clips longer than 10 minutes are refused (they are held in memory).
- Your board is stored in `%APPDATA%\RustSoundboard\board.json`.

## Using the soundboard in a call (VB-Cable)
Call apps only listen to a microphone. A virtual audio cable makes the soundboard look like one.
[VB-Cable](https://vb-audio.com/Cable/) is a free virtual cable: it adds a playback device called
**CABLE Input** and a matching recording device called **CABLE Output**. Anything played into
*CABLE Input* comes out of *CABLE Output*.

### 1. Install
1. Download VB-Cable from vb-audio.com/Cable, unzip it, right-click `VBCABLE_Setup_x64.exe` and choose *Run as administrator*, then click *Install Driver*.
2. Restart Windows.

### 2. Send the soundboard into the cable
In the soundboard, set **Output device** to **CABLE Input (VB-Audio Virtual Cable)**. If it is not in the list, click **Reconnect**.

### 3. Tell your call app to use the cable as its microphone
- **Discord:** User Settings > Voice & Video > Input Device > *CABLE Output*
- **Zoom:** Settings > Audio > Microphone > *CABLE Output*
- **Microsoft Teams:** Settings > Devices > Microphone > *CABLE Output*
- **Google Meet (browser):** Settings > Audio > Microphone > *CABLE Output*
- **OBS:** add an *Audio Input Capture* source and choose *CABLE Output*

### 4. Let people hear your voice too
If the call app listens only to the cable, others hear the sounds but not you. Choose one:

**Option A - Windows only (simple):**
1. Right-click the speaker icon > *Sound settings* > *More sound settings* (Windows 11: System > Sound > More sound settings).
2. *Recording* tab > double-click your real microphone > *Listen* tab.
3. Tick **Listen to this device** and set *Playback through this device* to **CABLE Input**. Click OK.

**Option B - more control:** install [VoiceMeeter Banana](https://vb-audio.com/Voicemeeter/banana.htm) (free) and mix your mic and the soundboard there, with separate volume sliders.

### 5. Hear the sounds yourself
The soundboard now plays only into the cable, so you will not hear it. In the *Recording* tab, double-click
**CABLE Output** > *Listen* tab > tick **Listen to this device** and choose your headphones or speakers.
(Do not use the headphones as the soundboard's output as well, or the sound will play twice.)

### 6. Test it
Join a call with a friend (or record with Windows Sound Recorder using *CABLE Output* as the input), press a pad, and confirm it is heard.

### Troubleshooting
- **Others cannot hear the sounds:** check the call app's microphone is *CABLE Output*, and that the soundboard output is *CABLE Input*. Click *Reconnect* after installing or changing devices.
- **Sounds are cut off or muffled:** turn off noise suppression / noise cancellation in the call app (in Zoom use *Original sound*). They treat non-speech audio as noise.
- **Echo or doubled sound:** you are hearing the sound through two paths (see step 5).
- **Hotkeys do nothing in a game or call:** hotkeys only work when the soundboard window has focus; click the pad instead or alt-tab to it.
- **Output device missing after unplugging/plugging:** click *Reconnect*.

## Build from source
1. Install Rust from https://rustup.rs (on Windows it asks you to install the Visual Studio C++ Build Tools - accept).
2. In this folder run:

       cargo run --release

   The program is `target\release\rust-soundboard.exe`.

Project layout: `src/main.rs` (window, pads, input), `src/audio.rs` (decoding, playback, output device),
`src/config.rs` (saved board).

## Releases
Pushing a tag such as `v0.1.0` makes GitHub Actions build `RustSoundboard.exe` and attach it to a Release.

## Known limitations
- Hotkeys are not global (window must be focused)
- Windows is the supported platform
- Sound files are referenced, not copied into the app

## License
MIT - see `LICENSE`.
.md…]()
