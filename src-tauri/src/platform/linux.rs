use crate::platform::{
    AccessibilityStatus, ApplyOutcome, PlatformBridge, SelectionBounds, SelectionContext,
};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

/// Tracks the last external Hyprland window (`address` + whether it's a terminal)
/// so Itzam can refocus the exact tiled window and send `CTRL+V` / `CTRL_SHIFT+V`.
#[derive(Debug, Clone, Default)]
struct HyprlandTarget {
    address: Option<String>,
    is_terminal: bool,
}

static LAST_HYPRLAND_TARGET: Mutex<Option<HyprlandTarget>> = Mutex::new(None);

/// Path to the local Unix domain socket used by `itzam --trigger` on Linux / Omarchy.
pub fn trigger_socket_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.trim().is_empty() {
            return PathBuf::from(runtime_dir).join("itzam.sock");
        }
    }
    PathBuf::from("/tmp/itzam-trigger.sock")
}

/// Send a `<1 ms` wakeup ping to an already-running Itzam instance (`itzam --trigger`).
/// Returns `true` if delivered so the CLI invocation can exit immediately.
pub fn send_trigger_to_running_instance() -> bool {
    let sock = trigger_socket_path();
    let Ok(mut stream) = UnixStream::connect(&sock) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    stream.write_all(b"trigger\n").is_ok()
}

/// Spawn the background Unix socket listener that handles `itzam --trigger` pings
/// from Hyprland/Omarchy keybindings (`bindd = SUPER SHIFT, G, ..., exec, itzam --trigger`).
pub fn start_trigger_socket_listener(
    on_trigger: Box<dyn Fn() + Send + Sync + 'static>,
) -> Result<(), String> {
    let sock = trigger_socket_path();
    if sock.exists() {
        let _ = std::fs::remove_file(&sock);
    }
    let listener = UnixListener::bind(&sock)
        .map_err(|e| format!("Failed to bind Linux trigger socket {}: {e}", sock.display()))?;

    thread::Builder::new()
        .name("itzam-trigger-socket".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() && line.trim() == "trigger" {
                    on_trigger();
                }
            }
        })
        .map_err(|e| format!("Failed to spawn trigger socket thread: {e}"))?;

    log::info!("Linux/Omarchy trigger socket listening at {}", sock.display());
    Ok(())
}

/// Detect whether Itzam is running inside a Hyprland compositor (e.g. Omarchy Linux).
pub fn is_hyprland_session() -> bool {
    std::env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .is_ok_and(|v| !v.trim().is_empty())
        && command_exists("hyprctl")
}

/// Canonical Hyprland / Omarchy configuration snippet (`~/.config/hypr/itzam.conf`).
pub fn hyprland_config_snippet() -> &'static str {
    "# Itzam — Omarchy / Hyprland Integration\n\
     bindd = SUPER SHIFT, G, Itzam Rewrite, exec, itzam --trigger\n\
     windowrulev2 = float, title:^(Itzam Overlay)$\n\
     windowrulev2 = pin, title:^(Itzam Overlay)$\n\
     windowrulev2 = noborder, title:^(Itzam Overlay)$\n\
     windowrulev2 = noshadow, title:^(Itzam Overlay)$\n\
     windowrulev2 = noanim, title:^(Itzam Overlay)$\n\
     windowrulev2 = stayfocused, title:^(Itzam Overlay)$\n"
}

/// Install `~/.config/hypr/itzam.conf` and add a `source = ~/.config/hypr/itzam.conf`
/// line to `~/.config/hypr/hyprland.conf` if missing, then reload Hyprland.
pub fn install_hyprland_config() -> Result<String, String> {
    let home = dirs::home_dir().ok_or_else(|| "Unable to locate home directory".to_string())?;
    let hypr_dir = home.join(".config").join("hypr");
    std::fs::create_dir_all(&hypr_dir)
        .map_err(|e| format!("Failed to create ~/.config/hypr: {e}"))?;

    let itzam_conf = hypr_dir.join("itzam.conf");
    std::fs::write(&itzam_conf, hyprland_config_snippet())
        .map_err(|e| format!("Failed to write {}: {e}", itzam_conf.display()))?;

    let main_conf = hypr_dir.join("hyprland.conf");
    let source_line = "source = ~/.config/hypr/itzam.conf";
    if main_conf.exists() {
        let existing = std::fs::read_to_string(&main_conf).unwrap_or_default();
        if !existing.contains("itzam.conf") {
            let mut updated = existing;
            if !updated.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str("\n# Itzam local writing assistant\n");
            updated.push_str(source_line);
            updated.push('\n');
            std::fs::write(&main_conf, updated)
                .map_err(|e| format!("Failed to update hyprland.conf: {e}"))?;
        }
    }

    if command_exists("hyprctl") {
        let _ = Command::new("hyprctl")
            .arg("reload")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    Ok(itzam_conf.to_string_lossy().into_owned())
}

pub(crate) fn is_linux_terminal_class(class: Option<&str>) -> bool {
    let Some(c) = class else {
        return false;
    };
    let lower = c.to_ascii_lowercase();
    [
        "ghostty",
        "alacritty",
        "kitty",
        "wezterm",
        "foot",
        "rio",
        "konsole",
        "gnome-terminal",
        "tilix",
        "terminator",
        "xterm",
        "urxvt",
    ]
    .iter()
    .any(|pat| lower.contains(pat))
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HyprlandMonitor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub reserved_left: f64,
    pub reserved_top: f64,
    pub reserved_right: f64,
    pub reserved_bottom: f64,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HyprlandActiveWindow {
    pub address: Option<String>,
    pub class: Option<String>,
    pub title: Option<String>,
    pub bounds: Option<SelectionBounds>,
}

/// Parse `hyprctl activewindow -j` JSON output.
pub(crate) fn parse_hyprland_active_window(json_str: &str) -> Option<HyprlandActiveWindow> {
    let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let address = val["address"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0x0")
        .map(String::from);
    let class = val["class"]
        .as_str()
        .or_else(|| val["initialClass"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let title = val["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let bounds = match (
        val["at"][0].as_f64(),
        val["at"][1].as_f64(),
        val["size"][0].as_f64(),
        val["size"][1].as_f64(),
    ) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(SelectionBounds {
            x,
            y,
            width: w,
            height: h,
        }),
        _ => None,
    };

    if address.is_none() && class.is_none() && title.is_none() {
        return None;
    }

    Some(HyprlandActiveWindow {
        address,
        class,
        title,
        bounds,
    })
}

/// Parse `hyprctl cursorpos` output (`"842, 610"`).
pub(crate) fn parse_hyprland_cursorpos(output: &str) -> Option<(f64, f64)> {
    let (lhs, rhs) = output.trim().split_once(',')?;
    let x = lhs.trim().parse::<f64>().ok()?;
    let y = rhs.trim().parse::<f64>().ok()?;
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

/// Parse `hyprctl monitors -j` JSON output including Waybar `reserved: [L, T, R, B]` insets.
pub(crate) fn parse_hyprland_monitors(json_str: &str) -> Vec<HyprlandMonitor> {
    let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(json_str)
    else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|m| {
            let scale = m["scale"].as_f64().unwrap_or(1.0).max(0.5);
            let x = m["x"].as_f64()?;
            let y = m["y"].as_f64()?;
            let width = m["width"].as_f64()? / scale;
            let height = m["height"].as_f64()? / scale;
            let reserved_left = m["reserved"][0].as_f64().unwrap_or(0.0);
            let reserved_top = m["reserved"][1].as_f64().unwrap_or(0.0);
            let reserved_right = m["reserved"][2].as_f64().unwrap_or(0.0);
            let reserved_bottom = m["reserved"][3].as_f64().unwrap_or(0.0);
            let focused = m["focused"].as_bool().unwrap_or(false);
            Some(HyprlandMonitor {
                x,
                y,
                width,
                height,
                reserved_left,
                reserved_top,
                reserved_right,
                reserved_bottom,
                focused,
            })
        })
        .collect()
}

/// Compute clamped top-left overlay `(x, y)` near cursor inside the active Hyprland monitor's
/// work area (respecting Waybar / reserved edges and flipping above when near bottom).
pub(crate) fn compute_hyprland_overlay_position(
    cursor: (f64, f64),
    monitors: &[HyprlandMonitor],
    overlay_size: (f64, f64),
) -> (i32, i32) {
    let margin = 10.0;
    let gap = 12.0;
    let (ow, oh) = overlay_size;

    let monitor = monitors
        .iter()
        .find(|m| {
            cursor.0 >= m.x
                && cursor.0 <= m.x + m.width
                && cursor.1 >= m.y
                && cursor.1 <= m.y + m.height
        })
        .or_else(|| monitors.iter().find(|m| m.focused))
        .or_else(|| monitors.first());

    let Some(m) = monitor else {
        return (cursor.0.round() as i32, cursor.1.round() as i32);
    };

    let min_x = m.x + m.reserved_left + margin;
    let max_x = (m.x + m.width - m.reserved_right - ow - margin).max(min_x);
    let min_y = m.y + m.reserved_top + margin;
    let max_y = (m.y + m.height - m.reserved_bottom - oh - margin).max(min_y);

    let mut x = cursor.0 + gap;
    let mut y = cursor.1 + gap;
    if x > max_x {
        x = cursor.0 - ow - gap;
    }
    if y > max_y {
        y = cursor.1 - oh - gap;
    }

    (
        x.clamp(min_x, max_x).round() as i32,
        y.clamp(min_y, max_y).round() as i32,
    )
}

fn detect_active_window_hyprland() -> ActiveWindowMeta {
    let Some(raw) = run_stdout("hyprctl", &["activewindow", "-j"]) else {
        return ActiveWindowMeta::default();
    };
    let Some(win) = parse_hyprland_active_window(&raw) else {
        return ActiveWindowMeta::default();
    };

    let is_terminal = is_linux_terminal_class(win.class.as_deref());
    if let Ok(mut guard) = LAST_HYPRLAND_TARGET.lock() {
        *guard = Some(HyprlandTarget {
            address: win.address.clone(),
            is_terminal,
        });
    }

    let app_id = win.class.as_deref().map(|c| c.to_ascii_lowercase());
    ActiveWindowMeta {
        app_id,
        app_name: win.class,
        window_title: win.title,
        bounds: win.bounds,
        is_terminal,
    }
}

/// Send `CTRL, <key>` (or `CTRL_SHIFT, <key>` for terminals) directly to a Hyprland window
/// via `hyprctl dispatch sendshortcut` — zero external `wtype` / `ydotool` required on Omarchy!
fn hyprland_send_shortcut(key: &str, address: Option<&str>, is_terminal: bool) -> bool {
    let mods = if is_terminal { "CTRL_SHIFT" } else { "CTRL" };
    let target = match address {
        Some(addr) if !addr.is_empty() => format!("address:{addr}"),
        _ => String::new(),
    };
    let arg = format!("{mods}, {key}, {target}");
    Command::new("hyprctl")
        .args(["dispatch", "sendshortcut", &arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn hyprland_focus_window(address: &str) {
    let target = format!("address:{address}");
    let _ = Command::new("hyprctl")
        .args(["dispatch", "focuswindow", &target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Non-destructive `CTRL+C` / `CTRL_SHIFT+C` capture on Hyprland when `wl-paste --primary`
/// is empty (e.g. Electron apps or terminals that don't sync PRIMARY selection).
fn hyprland_silent_copy_capture(address: Option<&str>, is_terminal: bool) -> Option<String> {
    let previous = read_clipboard(DisplayServer::Wayland);
    if !hyprland_send_shortcut("c", address, is_terminal) {
        return None;
    }

    let mut captured: Option<String> = None;
    for _ in 0..8 {
        thread::sleep(Duration::from_millis(20));
        let now = read_clipboard(DisplayServer::Wayland);
        if now != previous {
            captured = now.filter(|s| !s.trim().is_empty());
            break;
        }
    }

    // Restore original clipboard immediately
    match previous {
        Some(prev) if !prev.is_empty() => {
            let _ = write_clipboard(DisplayServer::Wayland, &prev);
        }
        _ => clear_clipboard(DisplayServer::Wayland),
    }

    captured
}

/// Active Linux display server session type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayServer {
    Wayland,
    X11,
}

/// Linux `PlatformBridge` supporting both X11 and Wayland sessions.
///
/// Design highlights:
/// - **Display server detection**: inspects `XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, and `DISPLAY`
///   (preferring Wayland when `WAYLAND_DISPLAY` is active even under XWayland).
/// - **Clipboard & primary selection**: uses `wl-copy` / `wl-paste` on Wayland and `xclip` / `xsel`
///   on X11, always detaching stdout/stderr when spawning selection-owner processes so daemonized
///   clipboard holders never block.
/// - **Active window metadata (X11)**: queries `xdotool` with an `xprop` fallback for window class
///   (`WM_CLASS`) and title (`_NET_WM_NAME` / `WM_NAME`) so Context Profiles match accurately.
/// - **Wayland-safe workflow**: supports global shortcut invocation, primary selection capture
///   with clipboard fallback, and silent paste via `wtype` (or graceful fallback to clipboard copy).
/// - **Privacy invariant**: user text and clipboard contents are never logged or persisted.
pub struct LinuxBridge;

impl LinuxBridge {
    pub fn new() -> Self {
        Self
    }

    pub fn display_server(&self) -> DisplayServer {
        detect_display_server()
    }
}

impl Default for LinuxBridge {
    fn default() -> Self {
        Self::new()
    }
}

/// Detect the active Linux display server from environment variables.
pub fn detect_display_server() -> DisplayServer {
    detect_display_server_from_env(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("DISPLAY").ok().as_deref(),
    )
}

pub(crate) fn detect_display_server_from_env(
    xdg_session_type: Option<&str>,
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
) -> DisplayServer {
    if wayland_display.is_some_and(|v| !v.trim().is_empty()) {
        return DisplayServer::Wayland;
    }
    if xdg_session_type.is_some_and(|v| v.trim().eq_ignore_ascii_case("wayland")) {
        return DisplayServer::Wayland;
    }
    if x11_display.is_some_and(|v| !v.trim().is_empty()) {
        return DisplayServer::X11;
    }
    if xdg_session_type.is_some_and(|v| v.trim().eq_ignore_ascii_case("x11")) {
        return DisplayServer::X11;
    }
    DisplayServer::X11
}

/// Check whether an executable exists on `PATH` without spawning a shell.
fn command_exists(binary: &str) -> bool {
    let path_var = match std::env::var_os("PATH") {
        Some(v) => v,
        None => return false,
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return true;
        }
    }
    false
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// Run a command and capture its UTF-8 stdout if it exits successfully.
fn run_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Write bytes to a clipboard helper's stdin.
///
/// IMPORTANT: `wl-copy` and `xclip -i` fork a background process to serve the selection until
/// another application claims ownership. Leaving stdout/stderr as pipes would cause `wait()`
/// to hang indefinitely; we therefore attach `Stdio::null()` to both.
fn run_with_stdin_detached(program: &str, args: &[&str], payload: &[u8]) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn {program}: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload)
            .map_err(|e| format!("Failed writing to {program} stdin: {e}"))?;
        // Dropping `stdin` closes EOF so the helper can read and fork cleanly.
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for {program}: {e}"))?;
    if !status.success() {
        return Err(format!("{program} exited with status {status}"));
    }
    Ok(())
}

/// Read standard clipboard contents (for non-destructive save/restore).
fn read_clipboard(ds: DisplayServer) -> Option<String> {
    match ds {
        DisplayServer::Wayland => {
            if command_exists("wl-paste") {
                return run_stdout("wl-paste", &["--no-newline"]);
            }
            // Fallback for XWayland setups where only X11 clipboard tools are installed
            read_clipboard_x11()
        }
        DisplayServer::X11 => read_clipboard_x11(),
    }
}

fn read_clipboard_x11() -> Option<String> {
    if command_exists("xclip") {
        run_stdout("xclip", &["-o", "-selection", "clipboard"])
    } else if command_exists("xsel") {
        run_stdout("xsel", &["-o", "-b"])
    } else {
        None
    }
}

/// Read the active primary (highlighted) selection.
fn read_primary_selection(ds: DisplayServer) -> Option<String> {
    match ds {
        DisplayServer::Wayland => {
            if command_exists("wl-paste") {
                if let Some(primary) =
                    run_stdout("wl-paste", &["--primary", "--no-newline"]).filter(|s| !s.is_empty())
                {
                    return Some(primary);
                }
            }
            // Fallback for XWayland windows if wl-paste primary is unavailable
            read_primary_x11()
        }
        DisplayServer::X11 => read_primary_x11(),
    }
}

fn read_primary_x11() -> Option<String> {
    if command_exists("xclip") {
        run_stdout("xclip", &["-o", "-selection", "primary"])
    } else if command_exists("xsel") {
        run_stdout("xsel", &["-o", "-p"])
    } else {
        None
    }
}

/// Write plain UTF-8 text to the system clipboard.
fn write_clipboard(ds: DisplayServer, text: &str) -> Result<(), String> {
    match ds {
        DisplayServer::Wayland => {
            if command_exists("wl-copy") {
                return run_with_stdin_detached("wl-copy", &[], text.as_bytes());
            }
            write_clipboard_x11(text).map_err(|_| {
                "No Wayland clipboard tool found. Install `wl-clipboard` (wl-copy / wl-paste)."
                    .into()
            })
        }
        DisplayServer::X11 => write_clipboard_x11(text),
    }
}

fn write_clipboard_x11(text: &str) -> Result<(), String> {
    if command_exists("xclip") {
        run_with_stdin_detached("xclip", &["-i", "-selection", "clipboard"], text.as_bytes())
    } else if command_exists("xsel") {
        run_with_stdin_detached("xsel", &["-i", "-b"], text.as_bytes())
    } else {
        Err("No X11 clipboard tool found. Install `xclip` or `xsel`.".into())
    }
}

/// Clear clipboard if there was no prior clipboard text to restore.
fn clear_clipboard(ds: DisplayServer) {
    match ds {
        DisplayServer::Wayland => {
            if command_exists("wl-copy") {
                let _ = Command::new("wl-copy")
                    .arg("--clear")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
        DisplayServer::X11 => {
            let _ = write_clipboard_x11("");
        }
    }
}

/// Synthesize `Ctrl+V` using `xdotool` (X11) or `wtype` (Wayland).
/// Returns `Ok(true)` if paste was synthesized, `Ok(false)` if no paste tool is available.
fn synthesize_ctrl_v(ds: DisplayServer) -> Result<bool, String> {
    match ds {
        DisplayServer::Wayland => {
            if !command_exists("wtype") {
                return Ok(false);
            }
            let status = Command::new("wtype")
                .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("wtype failed: {e}"))?;
            Ok(status.success())
        }
        DisplayServer::X11 => {
            if !command_exists("xdotool") {
                return Ok(false);
            }
            let status = Command::new("xdotool")
                .args(["key", "--clearmodifiers", "ctrl+v"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("xdotool failed: {e}"))?;
            Ok(status.success())
        }
    }
}

#[derive(Debug, Default)]
struct ActiveWindowMeta {
    app_id: Option<String>,
    app_name: Option<String>,
    window_title: Option<String>,
    bounds: Option<SelectionBounds>,
    is_terminal: bool,
}

/// Detect the active window's class, display name, title, and geometry on X11.
/// Tries `xdotool` first, falling back to `xprop` when `xdotool` is not installed.
fn detect_active_window_x11() -> ActiveWindowMeta {
    if command_exists("xdotool") {
        if let Some(wid_raw) = run_stdout("xdotool", &["getactivewindow"]) {
            let wid = wid_raw.trim();
            if !wid.is_empty() {
                let window_title = run_stdout("xdotool", &["getwindowname", wid])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                let class_raw = run_stdout("xdotool", &["getwindowclassname", wid])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                let app_id = class_raw.as_deref().map(|c| c.to_ascii_lowercase());
                let app_name = class_raw;

                let bounds = run_stdout("xdotool", &["getwindowgeometry", "--shell", wid])
                    .and_then(|s| parse_xdotool_geometry(&s));

                if app_id.is_some() || window_title.is_some() {
                    return ActiveWindowMeta {
                        app_id,
                        app_name,
                        window_title,
                        bounds,
                        is_terminal: false,
                    };
                }
            }
        }
    }

    if command_exists("xprop") {
        if let Some(root_out) = run_stdout("xprop", &["-root", "_NET_ACTIVE_WINDOW"]) {
            if let Some(wid) = parse_xprop_active_window_id(&root_out) {
                if let Some(props) = run_stdout(
                    "xprop",
                    &["-id", &wid, "WM_CLASS", "_NET_WM_NAME", "WM_NAME"],
                ) {
                    let (app_id, app_name) = parse_xprop_wm_class(&props);
                    let window_title = parse_xprop_wm_name(&props);
                    return ActiveWindowMeta {
                        app_id,
                        app_name,
                        window_title,
                        bounds: None,
                        is_terminal: false,
                    };
                }
            }
        }
    }

    ActiveWindowMeta::default()
}

/// Parse `_NET_ACTIVE_WINDOW(WINDOW): window id # 0x4200007` into `"0x4200007"`.
pub(crate) fn parse_xprop_active_window_id(output: &str) -> Option<String> {
    let idx = output.find("0x")?;
    let hex_part: String = output[idx..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit() || *c == 'x' || *c == 'X')
        .collect();
    if hex_part.len() > 2 && hex_part != "0x0" {
        Some(hex_part)
    } else {
        None
    }
}

/// Parse `WM_CLASS(STRING) = "google-chrome", "Google-chrome"` into `(Some("google-chrome"), Some("Google-chrome"))`.
pub(crate) fn parse_xprop_wm_class(output: &str) -> (Option<String>, Option<String>) {
    for line in output.lines() {
        if let Some(rhs) = line.strip_prefix("WM_CLASS(") {
            if let Some((_, values)) = rhs.split_once('=') {
                let quoted = extract_quoted_strings(values);
                let instance = quoted.first().cloned();
                let class_name = quoted.get(1).cloned().or_else(|| instance.clone());
                let app_id = instance
                    .or_else(|| class_name.clone())
                    .map(|s| s.to_ascii_lowercase());
                return (app_id, class_name);
            }
        }
    }
    (None, None)
}

/// Parse `_NET_WM_NAME(UTF8_STRING) = "..."` (preferred) or `WM_NAME(STRING) = "..."`.
pub(crate) fn parse_xprop_wm_name(output: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    for line in output.lines() {
        if line.starts_with("_NET_WM_NAME(") {
            if let Some((_, rhs)) = line.split_once('=') {
                if let Some(title) = extract_quoted_strings(rhs)
                    .into_iter()
                    .next()
                    .filter(|s| !s.trim().is_empty())
                {
                    return Some(title);
                }
            }
        } else if line.starts_with("WM_NAME(") && fallback.is_none() {
            if let Some((_, rhs)) = line.split_once('=') {
                fallback = extract_quoted_strings(rhs)
                    .into_iter()
                    .next()
                    .filter(|s| !s.trim().is_empty());
            }
        }
    }
    fallback
}

/// Extract double-quoted string literals from an `xprop` value expression, handling `\"` escapes.
fn extract_quoted_strings(input: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut buf = String::new();
            let mut escaped = false;
            for inner in chars.by_ref() {
                if escaped {
                    buf.push(inner);
                    escaped = false;
                } else if inner == '\\' {
                    escaped = true;
                } else if inner == '"' {
                    break;
                } else {
                    buf.push(inner);
                }
            }
            results.push(buf);
        }
    }
    results
}

/// Parse `xdotool getwindowgeometry --shell` output (`X=100\nY=200\nWIDTH=800\nHEIGHT=600`).
pub(crate) fn parse_xdotool_geometry(output: &str) -> Option<SelectionBounds> {
    let mut x = None;
    let mut y = None;
    let mut width = None;
    let mut height = None;
    for line in output.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k {
                "X" => x = v.parse::<f64>().ok(),
                "Y" => y = v.parse::<f64>().ok(),
                "WIDTH" => width = v.parse::<f64>().ok(),
                "HEIGHT" => height = v.parse::<f64>().ok(),
                _ => {}
            }
        }
    }
    Some(SelectionBounds {
        x: x?,
        y: y?,
        width: width?,
        height: height?,
    })
}

/// Position the overlay near cursor/selection bounds.
/// - On **Omarchy / Hyprland**: uses `hyprctl cursorpos` + `hyprctl monitors -j` (Waybar-aware)
///   and `hyprctl dispatch movewindowpixel exact X Y,title:^(Itzam Overlay)$`.
/// - On X11: positions directly via `set_position`.
/// - On generic Wayland: centers cleanly.
pub fn position_overlay_near_selection(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
) -> Result<(), String> {
    let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
    let overlay_size = match window.outer_size() {
        Ok(sz) if sz.width > 0 && sz.height > 0 => (sz.width as f64 / scale, sz.height as f64 / scale),
        _ => (244.0, 270.0),
    };
    position_overlay_with_size(window, bounds, overlay_size)
}

pub fn position_overlay_with_size(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
    overlay_size: (f64, f64),
) -> Result<(), String> {
    if is_hyprland_session() {
        if let Some(cursor) = run_stdout("hyprctl", &["cursorpos"]).and_then(|s| parse_hyprland_cursorpos(&s)) {
            let monitors = run_stdout("hyprctl", &["monitors", "-j"])
                .map(|s| parse_hyprland_monitors(&s))
                .unwrap_or_default();
            let (tx, ty) = compute_hyprland_overlay_position(cursor, &monitors, overlay_size);
            let move_arg = format!("exact {tx} {ty},title:^(Itzam Overlay)$");
            let _ = Command::new("hyprctl")
                .args(["dispatch", "movewindowpixel", &move_arg])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            return Ok(());
        }
    }

    if detect_display_server() == DisplayServer::X11 {
        if let Some(b) = bounds {
            let target_x = (b.x + b.width * 0.5).round() as i32;
            let target_y = (b.y + b.height * 0.35).round() as i32;
            if window
                .set_position(tauri::PhysicalPosition::new(target_x, target_y))
                .is_ok()
            {
                return Ok(());
            }
        }
    }
    window
        .center()
        .map_err(|e| format!("Failed to center Linux overlay: {e}"))
}

impl PlatformBridge for LinuxBridge {
    fn check_accessibility(&self) -> AccessibilityStatus {
        let ds = detect_display_server();
        match ds {
            DisplayServer::Wayland => {
                let has_wl_clip = command_exists("wl-copy") && command_exists("wl-paste");
                if is_hyprland_session() {
                    let instructions = if has_wl_clip {
                        "Omarchy / Hyprland detected (`hyprctl` + `wl-clipboard` ready): bind `itzam --trigger` to `Super+Shift+G` in Hyprland for native cursor positioning, Context Profiles, and silent paste."
                    } else {
                        "Omarchy / Hyprland detected: install `wl-clipboard` (`pacman -S wl-clipboard`) to enable selection capture and silent paste."
                    };
                    return AccessibilityStatus {
                        granted: has_wl_clip,
                        platform: "linux-hyprland".into(),
                        instructions: instructions.into(),
                    };
                }

                let has_wtype = command_exists("wtype");
                let instructions = match (has_wl_clip, has_wtype) {
                    (true, true) => {
                        "Wayland detected (`wl-clipboard` + `wtype` ready): use your global shortcut to trigger Itzam on selected text with silent auto-paste."
                    }
                    (true, false) => {
                        "Wayland detected (`wl-clipboard` ready): use your global shortcut to trigger Itzam. Install `wtype` for automatic silent paste (otherwise suggestions are copied to your clipboard)."
                    }
                    (false, _) => {
                        "Wayland detected: install `wl-clipboard` (for selection & clipboard capture) and optionally `wtype` (for automatic paste)."
                    }
                };

                AccessibilityStatus {
                    granted: has_wl_clip,
                    platform: "linux-wayland".into(),
                    instructions: instructions.into(),
                }
            }
            DisplayServer::X11 => {
                let has_clip = command_exists("xclip") || command_exists("xsel");
                let has_xdotool = command_exists("xdotool");
                let instructions = match (has_clip, has_xdotool) {
                    (true, true) => {
                        "X11 detected (`xclip`/`xsel` + `xdotool` ready): primary selection capture, active window profiling, and silent paste are enabled."
                    }
                    (true, false) => {
                        "X11 detected (`xclip`/`xsel` ready): install `xdotool` for active window detection and automatic silent paste (otherwise suggestions copy to clipboard)."
                    }
                    (false, _) => {
                        "X11 detected: install `xclip` (or `xsel`) and `xdotool` to enable selection capture and silent paste."
                    }
                };

                AccessibilityStatus {
                    granted: has_clip,
                    platform: "linux-x11".into(),
                    instructions: instructions.into(),
                }
            }
        }
    }

    fn capture_selection(&self) -> Result<Option<SelectionContext>, String> {
        let ds = detect_display_server();
        let hyprland = ds == DisplayServer::Wayland && is_hyprland_session();

        let meta = if hyprland {
            detect_active_window_hyprland()
        } else if ds == DisplayServer::X11 {
            detect_active_window_x11()
        } else {
            ActiveWindowMeta::default()
        };

        // 1. Capture primary (highlighted) selection first (<5 ms).
        // 2. On Hyprland, if primary is empty, try silent non-destructive CTRL+C / CTRL_SHIFT+C.
        // 3. On generic Wayland, fall back to regular clipboard.
        let hypr_addr = LAST_HYPRLAND_TARGET
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|t| t.address.clone()));

        let captured = read_primary_selection(ds)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                if hyprland {
                    hyprland_silent_copy_capture(hypr_addr.as_deref(), meta.is_terminal)
                } else {
                    None
                }
            })
            .or_else(|| {
                if ds == DisplayServer::Wayland {
                    read_clipboard(ds).filter(|s| !s.trim().is_empty())
                } else {
                    None
                }
            });

        let Some(text) = captured else {
            return Ok(None);
        };

        // Safe terminal default: Copy primary + explicit Paste button in overlay.
        let is_editable = !meta.is_terminal;

        Ok(Some(SelectionContext {
            text,
            is_editable,
            bounds: meta.bounds,
            app_id: meta.app_id,
            app_name: meta.app_name,
            window_title: meta.window_title,
        }))
    }

    fn apply_text(&self, text: &str, is_editable: bool) -> Result<ApplyOutcome, String> {
        let ds = detect_display_server();
        if !is_editable {
            write_clipboard(ds, text)?;
            return Ok(ApplyOutcome::CopiedReadOnly);
        }

        // Snapshot existing clipboard before writing transient replacement text
        let previous_clip = read_clipboard(ds);
        write_clipboard(ds, text)?;

        let pasted = if ds == DisplayServer::Wayland && is_hyprland_session() {
            let target = LAST_HYPRLAND_TARGET
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_default();
            if let Some(ref addr) = target.address {
                hyprland_focus_window(addr);
                thread::sleep(Duration::from_millis(55));
            }
            if hyprland_send_shortcut("v", target.address.as_deref(), target.is_terminal) {
                Ok(true)
            } else {
                synthesize_ctrl_v(ds)
            }
        } else {
            synthesize_ctrl_v(ds)
        };

        match pasted {
            Ok(true) => {
                // Allow receiving application time to read selection before restoring clipboard
                thread::sleep(Duration::from_millis(200));
                match previous_clip {
                    Some(prev) if !prev.is_empty() => {
                        if let Err(err) = write_clipboard(ds, &prev) {
                            log::debug!("Linux clipboard restore failed: {err}");
                        }
                    }
                    _ => clear_clipboard(ds),
                }
                Ok(ApplyOutcome::ReplacedSilentPaste)
            }
            Ok(false) => {
                log::info!(
                    "Linux paste helper (hyprctl/xdotool/wtype) unavailable; kept suggestion in clipboard"
                );
                Ok(ApplyOutcome::CopiedReadOnly)
            }
            Err(err) => {
                log::warn!("Linux silent paste failed ({err}); kept suggestion in clipboard");
                Ok(ApplyOutcome::CopiedReadOnly)
            }
        }
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        write_clipboard(detect_display_server(), text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_wayland_and_x11_sessions_accurately() {
        assert_eq!(
            detect_display_server_from_env(Some("wayland"), Some("wayland-0"), Some(":0")),
            DisplayServer::Wayland
        );
        // WAYLAND_DISPLAY wins even under XWayland when DISPLAY is also populated
        assert_eq!(
            detect_display_server_from_env(None, Some("wayland-1"), Some(":0")),
            DisplayServer::Wayland
        );
        assert_eq!(
            detect_display_server_from_env(Some("wayland"), None, Some(":0")),
            DisplayServer::Wayland
        );
        assert_eq!(
            detect_display_server_from_env(Some("x11"), None, Some(":0")),
            DisplayServer::X11
        );
        assert_eq!(
            detect_display_server_from_env(None, Some(""), Some(":1")),
            DisplayServer::X11
        );
    }

    #[test]
    fn parses_xprop_active_window_and_properties() {
        let root = "_NET_ACTIVE_WINDOW(WINDOW): window id # 0x3a00004\n";
        assert_eq!(
            parse_xprop_active_window_id(root),
            Some("0x3a00004".to_string())
        );
        assert_eq!(
            parse_xprop_active_window_id("_NET_ACTIVE_WINDOW(WINDOW): window id # 0x0"),
            None
        );

        let props = r#"
WM_CLASS(STRING) = "slack", "Slack"
_NET_WM_NAME(UTF8_STRING) = "Slack | #general — \"Design\""
WM_NAME(STRING) = "Fallback Title"
"#;
        let (app_id, app_name) = parse_xprop_wm_class(props);
        assert_eq!(app_id.as_deref(), Some("slack"));
        assert_eq!(app_name.as_deref(), Some("Slack"));
        assert_eq!(
            parse_xprop_wm_name(props).as_deref(),
            Some("Slack | #general — \"Design\"")
        );

        let legacy_only = "WM_NAME(STRING) = \"Inbox - Gmail - Firefox\"\n";
        assert_eq!(
            parse_xprop_wm_name(legacy_only).as_deref(),
            Some("Inbox - Gmail - Firefox")
        );
    }

    #[test]
    fn parses_xdotool_shell_geometry() {
        let geom = "WINDOW=58720260\nX=120\nY=80\nWIDTH=1280\nHEIGHT=720\nSCREEN=0\n";
        let bounds = parse_xdotool_geometry(geom).expect("valid geometry");
        assert_eq!(bounds.x, 120.0);
        assert_eq!(bounds.y, 80.0);
        assert_eq!(bounds.width, 1280.0);
        assert_eq!(bounds.height, 720.0);
    }

    #[test]
    fn parses_hyprland_active_window_and_terminals() {
        let json = r#"{
            "address": "0x55d8b2a1c400",
            "at": [20, 46],
            "size": [1880, 1014],
            "class": "com.mitchellh.ghostty",
            "title": "herdr — zsh"
        }"#;
        let win = parse_hyprland_active_window(json).expect("valid hyprland activewindow");
        assert_eq!(win.address.as_deref(), Some("0x55d8b2a1c400"));
        assert_eq!(win.class.as_deref(), Some("com.mitchellh.ghostty"));
        assert_eq!(win.title.as_deref(), Some("herdr — zsh"));
        assert!(is_linux_terminal_class(win.class.as_deref()));
        assert!(!is_linux_terminal_class(Some("chromium")));
    }

    #[test]
    fn computes_hyprland_cursor_overlay_position_respecting_waybar_and_bottom_edge() {
        assert_eq!(parse_hyprland_cursorpos("842, 610"), Some((842.0, 610.0)));
        let monitors_json = r#"[
            {
                "x": 0, "y": 0,
                "width": 2560, "height": 1440,
                "scale": 1.0,
                "reserved": [0, 32, 0, 0],
                "focused": true
            }
        ]"#;
        let monitors = parse_hyprland_monitors(monitors_json);
        assert_eq!(monitors.len(), 1);
        assert_eq!(monitors[0].reserved_top, 32.0);

        // Cursor near bottom-right should flip cleanly above and left
        let (x, y) = compute_hyprland_overlay_position((2500.0, 1400.0), &monitors, (244.0, 270.0));
        assert!(x >= 10 && x + 244 <= 2550);
        assert!(y >= 42 && y + 270 <= 1430);
    }
}
