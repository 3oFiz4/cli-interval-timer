# cli-interval-timer

A fast, lightweight Command Line interval timer rebuilt in **Rust** with an object-oriented architecture. Originally built in an hour for meditation on a laptop.

> **Note on the Python version (`timer.py`):** The original Python version is **slow** — it suffers from Python interpreter startup lag, heavy `rich` redraw overhead, `asyncio.sleep` timer drift, and global `keyboard` polling. Use the **Rust** version below for instant startup, drift-free monotonic timing, minimal CPU usage, and native audio playback.

---

![cmd_BRNOiYN3EH](https://github.com/user-attachments/assets/eba68322-4351-4580-8d8c-0b9e113ceb38)
---

## How to Use

```bash
# Single timer called 'X' for 1 hour 20 minutes with the 'bowl' alarm from ringtone/
timer 1h20m'X'[bowl]

# Sequential intervals (quote the string in PowerShell/bash so ';' isn't treated as a shell separator)
timer "1h20m'X'[bowl]; 5m'Y'[bell]"

# Save an interval sequence as a reusable template in template.json
timer --save-template "test" "1h20m'X'[bowl]"

# List all saved templates
timer -l

# Run a saved template (e.g., meditation_hour from template.json)
timer {meditation_hour}

# Show built-in help
timer --help
```

### Controls

- `<W>` — Pause / Resume
- `<Esc>` — Stop the looping final alarm
- `<Q>` — Force quit immediately
- `<Ctrl + C>` then `Y`/`N` — Prompt to confirm termination (`Y` = yes, `N` = no)

---

## Architecture (Rust OOP)

The Rust rewrite is structured around encapsulated objects and trait-based polymorphism:

- `TimerSpec`, `TimerEntry`, `IntervalSession` (`src/timer.rs`) — Drift-free countdown state machine using monotonic `Instant` clocks.
- `TimerParser` (`src/parser.rs`) — Single-pass, zero-regex duration and sequence parser with `{template}` expansion.
- `TemplateStorage` / `JsonTemplateStore` (`src/template.rs`) — Trait-abstracted JSON persistence for `template.json`.
- `AlarmPlayer` / `RodioAlarmPlayer` (`src/audio.rs`) — Dedicated audio worker thread for non-blocking `.wav` / `.mp3` playback with instant stop.
- `Renderer` / `TerminalTableRenderer` (`src/ui.rs`) — Single-flush buffered ANSI table rendering via `crossterm`.
- `InputController` (`src/input.rs`) — Event-driven raw-mode keyboard handling with RAII terminal cleanup.
- `TimerApp` (`src/app.rs`) — Composes all subsystems and orchestrates CLI commands and the live session loop.

---

## Setup (Rust — Recommended)

### Requirements

- [Rust toolchain](https://rustup.rs/) (`rustc` and `cargo`)

### Quick Start

```bash
cargo build --release
./target/release/timer 1m20s'TEST'[bowl]
```

### Install to PATH (default name: `timer`)

#### Windows

1. Build the optimized release binary:

   ```powershell
   cargo build --release
   ```

2. Create a folder for your CLI tools (for example `C:\Users\<your-name>\bin`) and copy:
   - `target\release\timer.exe`
   - `ringtone\` folder
   - `template.json`
3. Open **System Properties** -> **Advanced** -> **Environment Variables**.
4. Under **User variables** (or **System variables**), select `Path` -> **Edit** -> **New** -> add `C:\Users\<your-name>\bin`.
5. Click **OK** on all dialogs, reopen your terminal, and run:

   ```powershell
   timer 1m20s'TEST'[bowl]
   ```

#### macOS / Linux

```bash
cargo build --release
mkdir -p ~/.local/bin
cp target/release/timer ~/.local/bin/timer
cp -r ringtone template.json ~/.local/bin/
# Ensure ~/.local/bin is in your PATH
```

### Install to PATH with a Custom Name (e.g., `meditate` or `itimer`)

You can invoke the timer with any command name you prefer using either method:

#### Option A: Rename the compiled binary (fastest)

1. Build the release binary:

   ```powershell
   cargo build --release
   ```

2. Copy and rename `timer.exe` (or `timer` on macOS/Linux) into a folder on your `PATH`, along with `ringtone/` and `template.json`:

   ```powershell
   # Windows PowerShell example (custom name: "meditate")
   New-Item -ItemType Directory -Force "$env:USERPROFILE\bin"
   Copy-Item .\target\release\timer.exe "$env:USERPROFILE\bin\meditate.exe"
   Copy-Item -Recurse -Force .\ringtone "$env:USERPROFILE\bin\ringtone"
   Copy-Item -Force .\template.json "$env:USERPROFILE\bin\template.json"
   ```

   ```bash
   # macOS / Linux example (custom name: "meditate")
   mkdir -p ~/.local/bin
   cp target/release/timer ~/.local/bin/meditate
   cp -r ringtone template.json ~/.local/bin/
   ```

3. Make sure that folder (`C:\Users\<your-name>\bin` or `~/.local/bin`) is added to your `PATH` environment variable.
4. _(Optional)_ If you want to keep `ringtone/` and `template.json` in a different directory, set the `TIMER_HOME` environment variable to that directory:

   ```powershell
   setx TIMER_HOME "D:\path\to\cli-interval-timer"
   ```

5. Open a new terminal and run your custom command from anywhere:

   ```powershell
   meditate 1m20s'TEST'[bowl]
   ```

#### Option B: Change the binary name in `Cargo.toml` and install with Cargo

1. Edit `[[bin]]` in `Cargo.toml`:

   ```toml
   [[bin]]
   name = "meditate"
   path = "src/main.rs"
   ```

2. Install directly into Cargo's `bin` directory (already on your `PATH` if you installed Rust via `rustup`):

   ```bash
   cargo install --path .
   ```

3. Set `TIMER_HOME` to this repo folder so `meditate` finds `ringtone/` and `template.json` from any directory:

   ```powershell
   # Windows
   setx TIMER_HOME "D:\path\to\cli-interval-timer"
   ```

   ```bash
   # macOS / Linux (add to ~/.bashrc or ~/.zshrc)
   export TIMER_HOME="/path/to/cli-interval-timer"
   ```

---

## Legacy Python Version (Slow / Deprecated)

> **Warning:** The legacy Python version (`timer.py`) is significantly **slower** than the Rust version (high startup latency, higher CPU usage from polling, and timer drift over long intervals). It is kept only for reference.

If you still want to run the legacy Python script:

- Requirements: `pip install rich playsound keyboard`
- Run: `python timer.py 1m20s'TEST' [bowl]`
