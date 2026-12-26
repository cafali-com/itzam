use crate::platform::{
    AccessibilityStatus, ApplyOutcome, PlatformBridge, SelectionBounds, SelectionContext,
};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Tracks the last external Hyprland window (`address` + whether it's a terminal)
/// so Itzam can refocus the exact tiled window and send `CTRL+V` / `CTRL_SHIFT+V`.
#[derive(Debug, Clone, Default)]
struct HyprlandTarget {
    address: Option<String>,
    is_terminal: bool,
}

static LAST_HYPRLAND_TARGET: Mutex<Option<HyprlandTarget>> = Mutex::new(None);
/// Stores the overlay's current top-left `(x, y)` on Hyprland so in-place expansions
/// (pill -> menu -> submenu -> diff) keep the card anchored cleanly without jumping around.
static LAST_HYPRLAND_OVERLAY_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Clear cached overlay top-left position when a new overlay session starts or hides.
pub fn reset_hyprland_overlay_origin() {
    if let Ok(mut guard) = LAST_HYPRLAND_OVERLAY_POS.lock() {
        *guard = None;
    }
}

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

/// Ask an already-running Itzam to open its Settings window. Returns `true` only when it
/// answers, so a stale socket or a hung process never blocks a normal launch.
pub fn show_settings_in_running_instance() -> bool {
    socket_command_succeeds(&trigger_socket_path(), "settings")
}

fn socket_command_succeeds(sock: &Path, command: &str) -> bool {
    let Ok(mut stream) = UnixStream::connect(sock) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    if stream.write_all(format!("{command}\n").as_bytes()).is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == "ok"
}

/// Spawn the background Unix socket listener that handles `itzam --trigger` pings
/// and Omarchy bar-panel control commands (`status`, `settings`, `preview`, `unload`,
/// `toggle-enabled`, `quit`) over `$XDG_RUNTIME_DIR/itzam.sock`.
pub fn start_trigger_socket_listener(
    on_command: Box<dyn Fn(&str) -> Option<String> + Send + Sync + 'static>,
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
                let _ = conn.set_read_timeout(Some(Duration::from_millis(250)));
                let _ = conn.set_write_timeout(Some(Duration::from_millis(250)));
                let mut reader = BufReader::new(&conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let cmd = line.trim();
                    if !cmd.is_empty() {
                        if let Some(reply) = on_command(cmd) {
                            let mut writer = &conn;
                            let _ = writer.write_all(reply.as_bytes());
                            if !reply.ends_with('\n') {
                                let _ = writer.write_all(b"\n");
                            }
                        }
                    }
                }
            }
        })
        .map_err(|e| format!("Failed to spawn trigger socket thread: {e}"))?;

    log::info!("Linux/Omarchy trigger socket listening at {}", sock.display());
    Ok(())
}

/// Detect whether the native Omarchy Quickshell `itzam-panel` bar plugin is installed
/// so Itzam doesn't show a duplicate standard tray icon beside its Omarchy panel widget.
pub fn has_omarchy_panel_plugin() -> bool {
    let config_home = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")));
    let Some(cfg) = config_home else {
        return false;
    };
    cfg.join("omarchy")
        .join("plugins")
        .join("itzam-panel")
        .join("manifest.json")
        .exists()
}

/// Detect whether Itzam is running inside a Hyprland compositor (e.g. Omarchy Linux).
pub fn is_hyprland_session() -> bool {
    std::env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .is_ok_and(|v| !v.trim().is_empty())
        && command_exists("hyprctl")
}

/// Path to Omarchy's active theme palette (`$XDG_STATE_HOME/omarchy/current/theme/colors.toml`).
pub fn omarchy_colors_toml_path() -> Option<PathBuf> {
    if let Ok(state_home) = std::env::var("XDG_STATE_HOME") {
        if !state_home.trim().is_empty() {
            let candidate = PathBuf::from(state_home)
                .join("omarchy")
                .join("current")
                .join("theme")
                .join("colors.toml");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    let home = dirs::home_dir()?;
    let candidate = home
        .join(".local")
        .join("state")
        .join("omarchy")
        .join("current")
        .join("theme")
        .join("colors.toml");
    if candidate.exists() {
        Some(candidate)
    } else {
        None
    }
}

/// Parse a `#RRGGBB` (or `#RRGGBBAA`) hex color string into `(r, g, b)`.
pub(crate) fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let trimmed = raw
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .strip_prefix('#')?;
    if trimmed.len() != 6 && trimmed.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Extract the `foreground = "#RRGGBB"` color from an Omarchy `colors.toml` file.
pub(crate) fn parse_omarchy_foreground(content: &str) -> Option<(u8, u8, u8)> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            if key.trim() == "foreground" {
                let value_clean = value
                    .trim()
                    .split_whitespace()
                    .next()
                    .unwrap_or(value.trim());
                if let Some(rgb) = parse_hex_rgb(value_clean) {
                    return Some(rgb);
                }
            }
        }
    }
    None
}

/// Resolve the ideal RGB tint for the monochrome Linux tray icon.
///
/// Omarchy's Quickshell tray only auto-recolors icons whose freedesktop name ends in
/// `-symbolic`, whereas Tauri's `tray-icon` crate writes `tray-icon-<id>-<counter>.png`.
/// Reading Omarchy's active `colors.toml` `foreground` matches the bar's exact foreground
/// on both dark and light themes; outside Omarchy we default to crisp white `(255, 255, 255)`.
pub fn detect_tray_icon_rgb() -> (u8, u8, u8) {
    omarchy_colors_toml_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| parse_omarchy_foreground(&raw))
        .unwrap_or((255, 255, 255))
}

/// Resolve the command string for Hyprland bindings (`itzam --trigger` when installed on PATH,
/// or the absolute executable path during local dev runs).
fn resolved_trigger_command() -> String {
    if command_exists("itzam") {
        return "itzam --trigger".to_string();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(s) = exe.to_str() {
            return format!("{s} --trigger");
        }
    }
    "itzam --trigger".to_string()
}

/// Convert an Itzam shortcut string (e.g. `"Super+Shift+R"`, `"CommandOrControl+Shift+G"`,
/// `"Alt+Shift+E"`) into Omarchy Lua binding syntax (`"SUPER + SHIFT + R"`).
pub(crate) fn format_shortcut_for_hyprland_lua(shortcut: &str) -> String {
    let parts: Vec<String> = shortcut
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.to_ascii_lowercase().as_str() {
            "super" | "meta" | "cmd" | "command" => "SUPER".to_string(),
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => "CTRL".to_string(),
            "shift" => "SHIFT".to_string(),
            "alt" | "option" => "ALT".to_string(),
            other => other.to_ascii_uppercase(),
        })
        .collect();
    if parts.is_empty() {
        "SUPER + SHIFT + R".to_string()
    } else {
        parts.join(" + ")
    }
}

/// Convert an Itzam shortcut string into Hyprland `.conf` `bindd` format (`("SUPER SHIFT", "R")`).
pub(crate) fn format_shortcut_for_hyprland_conf(shortcut: &str) -> (String, String) {
    let lua = format_shortcut_for_hyprland_lua(shortcut);
    let tokens: Vec<&str> = lua.split(" + ").collect();
    if tokens.len() >= 2 {
        let mods = tokens[..tokens.len() - 1].join(" ");
        let key = tokens[tokens.len() - 1].to_string();
        (mods, key)
    } else {
        ("SUPER SHIFT".to_string(), "R".to_string())
    }
}

/// Format an Itzam shortcut string for crisp human-readable display (`"Super + Shift + R"`).
pub fn format_shortcut_display(shortcut: &str) -> String {
    let parts: Vec<String> = shortcut
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.to_ascii_lowercase().as_str() {
            "super" | "meta" | "cmd" | "command" => "Super".to_string(),
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" | "option" => "Alt".to_string(),
            other => other.to_ascii_uppercase(),
        })
        .collect();
    if parts.is_empty() {
        "Super + Shift + R".to_string()
    } else {
        parts.join(" + ")
    }
}

/// Canonical Omarchy Lua Hyprland snippet (`~/.config/hypr/itzam.lua`).
/// Syncs with the app's configured shortcut and disables Omarchy's `hyprbars` titlebar,
/// border, blur, shadow, focus-follows-mouse interference, and animations on the floating HUD.
pub fn omarchy_hyprland_lua_snippet(shortcut: &str, trigger_cmd: &str) -> String {
    let bind_keys = format_shortcut_for_hyprland_lua(shortcut);
    format!(
        "-- Itzam — Omarchy / Hyprland Integration\n\
         -- Global trigger shortcut (<1 ms Unix socket wakeup to running Itzam instance)\n\
         o.bind(\"{bind_keys}\", \"Itzam Rewrite\", \"{trigger_cmd}\")\n\
         \n\
         -- Keep Itzam's floating HUD frameless, transparent, blur-free, and non-stealing\n\
         o.window({{ class = \"^itzam$\", title = \"^Itzam Overlay$\" }}, {{\n\
           float = true,\n\
           pin = true,\n\
           border_size = 0,\n\
           no_blur = true,\n\
           no_shadow = true,\n\
           no_anim = true,\n\
           no_dim = true,\n\
           no_initial_focus = true,\n\
           no_follow_mouse = true,\n\
           opacity = \"1.0 override 1.0 override\",\n\
           [\"hyprbars:no_bar\"] = true,\n\
         }})\n"
    )
}

/// Canonical Hyprland 0.53+ `.conf` snippet (`~/.config/hypr/itzam.conf`) for non-Omarchy setups.
pub fn hyprland_config_snippet_for_shortcut(shortcut: &str, trigger_cmd: &str) -> String {
    let (mods, key) = format_shortcut_for_hyprland_conf(shortcut);
    format!(
        "# Itzam — Hyprland Integration (Hyprland 0.53+)\n\
         bindd = {mods}, {key}, Itzam Rewrite, exec, {trigger_cmd}\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, float on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, pin on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, border_size 0\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_blur on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_shadow on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_anim on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_dim on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_initial_focus on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, no_follow_mouse on\n\
         windowrule = match:class ^itzam$, match:title ^Itzam Overlay$, opacity 1.0 override 1.0 override\n"
    )
}

/// Install Hyprland integration synced to `shortcut` and reload Hyprland:
/// - On **Omarchy** (`~/.config/hypr/hyprland.lua` exists): writes `~/.config/hypr/itzam.lua`
///   and appends `require("hypr.itzam")` to `hyprland.lua` if missing.
/// - On **classic Hyprland** (`hyprland.conf`): writes `~/.config/hypr/itzam.conf` and appends
///   `source = ~/.config/hypr/itzam.conf` if missing.
pub fn install_hyprland_config_for_shortcut(shortcut: &str) -> Result<String, String> {
    let home = dirs::home_dir().ok_or_else(|| "Unable to locate home directory".to_string())?;
    let hypr_dir = home.join(".config").join("hypr");
    std::fs::create_dir_all(&hypr_dir)
        .map_err(|e| format!("Failed to create ~/.config/hypr: {e}"))?;

    let trigger_cmd = resolved_trigger_command();
    let lua_main = hypr_dir.join("hyprland.lua");
    let installed_path = if lua_main.exists() {
        let itzam_lua = hypr_dir.join("itzam.lua");
        std::fs::write(
            &itzam_lua,
            omarchy_hyprland_lua_snippet(shortcut, &trigger_cmd),
        )
        .map_err(|e| format!("Failed to write {}: {e}", itzam_lua.display()))?;

        let existing = std::fs::read_to_string(&lua_main).unwrap_or_default();
        if !existing.contains("hypr.itzam") {
            let mut updated = existing;
            if !updated.ends_with('\n') {
                updated.push('\n');
            }
            updated.push_str("\n-- Itzam local writing assistant\nrequire(\"hypr.itzam\")\n");
            std::fs::write(&lua_main, updated)
                .map_err(|e| format!("Failed to update hyprland.lua: {e}"))?;
        }
        itzam_lua
    } else {
        let itzam_conf = hypr_dir.join("itzam.conf");
        std::fs::write(
            &itzam_conf,
            hyprland_config_snippet_for_shortcut(shortcut, &trigger_cmd),
        )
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
        itzam_conf
    };

    if command_exists("hyprctl") {
        let _ = Command::new("hyprctl")
            .arg("reload")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    Ok(installed_path.to_string_lossy().into_owned())
}

pub fn install_hyprland_config() -> Result<String, String> {
    install_hyprland_config_for_shortcut("Super+Shift+R")
}

/// Signals emitted by the Wayland primary-selection & Hyprland event watchers so highlighting
/// text pops up the passive Trigger Pill and workspace/focus transitions dismiss cleanly.
#[derive(Debug)]
pub enum LinuxWatcherSignal {
    Selection(SelectionContext),
    ClearPill,
    WindowChanged,
    WorkspaceChanged,
}

/// Run a Hyprland 0.57+ Lua dispatcher expression (`hyprctl dispatch '<lua_expr>'`), falling back
/// to classic Hyprland `.conf` syntax (`hyprctl dispatch <legacy_name> <legacy_arg>`) on older installs.
fn hyprland_dispatch_lua_or_legacy(
    lua_expr: &str,
    legacy_name: &str,
    legacy_arg: &str,
) -> bool {
    if Command::new("hyprctl")
        .args(["dispatch", lua_expr])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return true;
    }
    Command::new("hyprctl")
        .args(["dispatch", legacy_name, legacy_arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Parse `org.fcitx.Fcitx.Controller1.DebugInfo` output to check whether ANY Wayland/X11/D-Bus
/// input context currently has text-input focus (`focus:1`).
///
/// On Wayland (`zwp_text_input_v3`), browsers (Chrome/Firefox), Telegram, Electron, GTK, and Qt
/// only activate an input context when an editable text input (`<input>`, `<textarea>`,
/// `contenteditable`, message box) has focus — static webpage selections report `focus:0`.
pub(crate) fn parse_fcitx5_has_focused_ic(debug_info: &str) -> bool {
    debug_info.contains("focus:1")
}

/// Determine whether the active Linux window's currently focused element is an editable text input.
/// - Terminals are always treated as non-editable for safe read-only defaults.
/// - When Fcitx5 is running (standard on Omarchy via `omarchy-fcitx5.service`), queries its
///   live `text-input-v3` focus state (`focus:1` vs `focus:0`) in <3 ms so selecting static
///   text on web pages never auto-pops the HUD.
/// - On GNOME, KDE, Linux Mint (Cinnamon), XFCE, and other desktops without Fcitx5, reads the
///   cached live state from our 0%-idle-CPU AT-SPI2 D-Bus focus watcher.
/// - Otherwise falls back to `!is_terminal`.
fn detect_linux_input_editable(is_terminal: bool) -> bool {
    if is_terminal {
        return false;
    }
    if command_exists("busctl") {
        if let Some(debug_info) = run_stdout(
            "busctl",
            &[
                "--user",
                "call",
                "org.fcitx.Fcitx5",
                "/controller",
                "org.fcitx.Fcitx.Controller1",
                "DebugInfo",
            ],
        ) {
            if debug_info.contains("InputContext") {
                return parse_fcitx5_has_focused_ic(&debug_info);
            }
        }
    }
    if let Some(atspi_editable) = crate::platform::linux_portal::last_atspi_editable_state() {
        return atspi_editable;
    }
    true
}

/// Identified Linux desktop environment / compositor for tailored UX and portal selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxDesktop {
    Hyprland,
    Gnome,
    Kde,
    Cinnamon,
    Xfce,
    Sway,
    Other,
}

pub fn detect_desktop_environment() -> LinuxDesktop {
    detect_desktop_environment_from_env(
        std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
        std::env::var("SWAYSOCK").ok().as_deref(),
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        std::env::var("DESKTOP_SESSION").ok().as_deref(),
    )
}

pub(crate) fn detect_desktop_environment_from_env(
    hypr_sig: Option<&str>,
    sway_sock: Option<&str>,
    xdg_current_desktop: Option<&str>,
    desktop_session: Option<&str>,
) -> LinuxDesktop {
    if hypr_sig.is_some_and(|v| !v.trim().is_empty()) {
        return LinuxDesktop::Hyprland;
    }
    if sway_sock.is_some_and(|v| !v.trim().is_empty()) {
        return LinuxDesktop::Sway;
    }
    let combined = format!(
        "{}:{}",
        xdg_current_desktop.unwrap_or(""),
        desktop_session.unwrap_or("")
    )
    .to_ascii_lowercase();
    if combined.contains("hyprland") {
        LinuxDesktop::Hyprland
    } else if combined.contains("sway") {
        LinuxDesktop::Sway
    } else if combined.contains("cinnamon") {
        LinuxDesktop::Cinnamon
    } else if combined.contains("kde") || combined.contains("plasma") {
        LinuxDesktop::Kde
    } else if combined.contains("gnome") || combined.contains("ubuntu") {
        LinuxDesktop::Gnome
    } else if combined.contains("xfce") {
        LinuxDesktop::Xfce
    } else {
        LinuxDesktop::Other
    }
}

/// Parse Sway's `swaymsg -t get_tree` JSON recursively to extract the focused window metadata.
pub(crate) fn parse_sway_focused_window(json_str: &str) -> Option<(Option<String>, Option<String>, Option<String>, Option<SelectionBounds>)> {
    fn find_focused(node: &serde_json::Value) -> Option<&serde_json::Value> {
        if node["focused"].as_bool() == Some(true)
            && (node["app_id"].is_string() || node["window_properties"].is_object())
        {
            return Some(node);
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(arr) = node[key].as_array() {
                for child in arr {
                    if let Some(found) = find_focused(child) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    let root: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let node = find_focused(&root)?;
    let class = node["app_id"]
        .as_str()
        .or_else(|| node["window_properties"]["class"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let title = node["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let rect = &node["rect"];
    let bounds = match (
        rect["x"].as_f64(),
        rect["y"].as_f64(),
        rect["width"].as_f64(),
        rect["height"].as_f64(),
    ) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(SelectionBounds {
            x,
            y,
            width: w,
            height: h,
        }),
        _ => None,
    };
    let app_id = class.as_deref().map(|c| c.to_ascii_lowercase());
    Some((app_id, class, title, bounds))
}

fn detect_active_window_wayland() -> ActiveWindowMeta {
    if is_hyprland_session() {
        return detect_active_window_hyprland();
    }
    match detect_desktop_environment() {
        LinuxDesktop::Sway if command_exists("swaymsg") => {
            if let Some(tree) = run_stdout("swaymsg", &["-t", "get_tree"]) {
                if let Some((app_id, app_name, window_title, bounds)) =
                    parse_sway_focused_window(&tree)
                {
                    let is_terminal = is_linux_terminal_class(app_id.as_deref());
                    return ActiveWindowMeta {
                        app_id,
                        app_name,
                        window_title,
                        bounds,
                        is_terminal,
                    };
                }
            }
        }
        LinuxDesktop::Kde if command_exists("kdotool") => {
            if let Some(wid) = run_stdout("kdotool", &["getactivewindow"]) {
                let wid = wid.trim();
                if !wid.is_empty() {
                    let class_raw = run_stdout("kdotool", &["getwindowclassname", wid])
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let window_title = run_stdout("kdotool", &["getwindowname", wid])
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let app_id = class_raw.as_deref().map(|c| c.to_ascii_lowercase());
                    let is_terminal = is_linux_terminal_class(app_id.as_deref());
                    return ActiveWindowMeta {
                        app_id,
                        app_name: class_raw,
                        window_title,
                        bounds: None,
                        is_terminal,
                    };
                }
            }
        }
        _ => {}
    }
    ActiveWindowMeta::default()
}

/// Query the current logical cursor `(x, y)` on Hyprland.
pub fn current_cursor_position() -> Option<(f64, f64)> {
    if !is_hyprland_session() {
        return None;
    }
    run_stdout("hyprctl", &["cursorpos"]).and_then(|s| parse_hyprland_cursorpos(&s))
}

fn spawn_hyprland_event_socket_watcher(
    on_signal: Arc<dyn Fn(LinuxWatcherSignal) + Send + Sync + 'static>,
) {
    let Ok(sig) = std::env::var("HYPRLAND_INSTANCE_SIGNATURE") else {
        return;
    };
    let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") else {
        return;
    };
    if sig.trim().is_empty() || runtime_dir.trim().is_empty() {
        return;
    }
    let sock_path = PathBuf::from(runtime_dir)
        .join("hypr")
        .join(sig)
        .join(".socket2.sock");
    if !sock_path.exists() {
        return;
    }

    let _ = thread::Builder::new()
        .name("itzam-hyprland-events".into())
        .spawn(move || {
            let Ok(stream) = UnixStream::connect(&sock_path) else {
                return;
            };
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            while let Ok(n) = reader.read_line(&mut line) {
                if n == 0 {
                    break;
                }
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("activewindow>>") {
                    let class = rest.split(',').next().unwrap_or("").trim();
                    if !class.eq_ignore_ascii_case("itzam")
                        && !class.eq_ignore_ascii_case("org.itzam.app")
                    {
                        on_signal(LinuxWatcherSignal::WindowChanged);
                    }
                } else if trimmed.starts_with("workspace>>")
                    || trimmed.starts_with("workspacev2>>")
                {
                    on_signal(LinuxWatcherSignal::WorkspaceChanged);
                }
                line.clear();
            }
        });
}

/// Spawn the Linux primary-selection & focus/dismiss watchers:
/// - Always starts the 0%-idle-CPU AT-SPI2 focus watcher for universal editable-field detection
///   (GNOME, KDE, Cinnamon/Mint, XFCE, Chrome, Firefox, Electron).
/// - On **Wayland**: spawns `wl-paste --primary --watch` (0% idle CPU) plus Hyprland's
///   `.socket2.sock` focus/workspace dismiss watcher when running on Hyprland.
/// - On **X11** (Linux Mint Cinnamon, XFCE, MATE, i3): spawns a lightweight PRIMARY selection
///   & active-window watcher using `xclip`/`xsel` + `xdotool`/`xprop`.
pub fn start_selection_watcher(
    on_signal: Box<dyn Fn(LinuxWatcherSignal) + Send + Sync + 'static>,
) -> Result<(), String> {
    crate::platform::linux_portal::start_atspi_focus_watcher();
    let on_signal: Arc<dyn Fn(LinuxWatcherSignal) + Send + Sync + 'static> = Arc::from(on_signal);

    if detect_display_server() == DisplayServer::X11 {
        return spawn_x11_selection_watcher(on_signal);
    }

    if is_hyprland_session() {
        spawn_hyprland_event_socket_watcher(on_signal.clone());
    }

    if !command_exists("wl-paste") {
        return Err("wl-paste not found; install wl-clipboard for auto-show on highlight".into());
    }

    let mut child = Command::new("wl-paste")
        .args(["--primary", "--watch", "echo", "changed"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn wl-paste primary watcher: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture wl-paste watcher stdout".to_string())?;

    let seq = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let last_emitted: Arc<Mutex<(String, Instant)>> = Arc::new(Mutex::new((
        String::new(),
        Instant::now() - Duration::from_secs(10),
    )));

    thread::Builder::new()
        .name("itzam-wayland-selection-watcher".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            // Keep child handle alive for the lifetime of this thread
            let mut _watcher_child = child;
            while let Ok(n) = reader.read_line(&mut line) {
                if n == 0 {
                    break;
                }
                line.clear();

                let my_seq = seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                let seq_ref = seq.clone();
                let signal_ref = on_signal.clone();
                let last_ref = last_emitted.clone();

                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(280));
                    if seq_ref.load(std::sync::atomic::Ordering::SeqCst) != my_seq {
                        return;
                    }

                    let meta = detect_active_window_wayland();

                    // Never trigger on text highlighted inside Itzam's own Settings or Overlay
                    if meta
                        .app_id
                        .as_deref()
                        .is_some_and(|id| id == "itzam" || id == "org.itzam.app")
                    {
                        return;
                    }

                    let primary = read_primary_selection(DisplayServer::Wayland)
                        .map(|s| s.trim().to_string())
                        .filter(|s| s.chars().count() >= 2);

                    let Some(text) = primary else {
                        signal_ref(LinuxWatcherSignal::ClearPill);
                        return;
                    };

                    // Deduplicate repeated primary-selection notifications for identical text
                    if let Ok(mut guard) = last_ref.lock() {
                        if guard.0 == text && guard.1.elapsed() < Duration::from_millis(1200) {
                            return;
                        }
                        *guard = (text.clone(), Instant::now());
                    }

                    let is_editable = detect_linux_input_editable(meta.is_terminal);
                    signal_ref(LinuxWatcherSignal::Selection(SelectionContext {
                        text,
                        is_editable,
                        bounds: meta.bounds,
                        app_id: meta.app_id,
                        app_name: meta.app_name,
                        window_title: meta.window_title,
                    }));
                });
            }
            let _ = _watcher_child.kill();
        })
        .map_err(|e| format!("Failed to spawn Wayland selection watcher thread: {e}"))?;

    log::info!("Wayland primary-selection highlight watcher started (`wl-paste --primary --watch`)");
    Ok(())
}

/// Lightweight X11 PRIMARY selection & active-window watcher for Linux Mint (Cinnamon),
/// XFCE, MATE, i3, and other X11 sessions.
fn spawn_x11_selection_watcher(
    on_signal: Arc<dyn Fn(LinuxWatcherSignal) + Send + Sync + 'static>,
) -> Result<(), String> {
    if !command_exists("xclip") && !command_exists("xsel") {
        return Err("xclip/xsel not found; install xclip for X11 auto-show on highlight".into());
    }

    thread::Builder::new()
        .name("itzam-x11-selection-watcher".into())
        .spawn(move || {
            let mut last_primary = read_primary_x11()
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let mut pending_text: Option<(String, Instant)> = None;
            let mut last_active_win = current_x11_active_window_id();

            loop {
                thread::sleep(Duration::from_millis(220));

                // Track active window switches to dismiss focused overlay cards cleanly
                let cur_win = current_x11_active_window_id();
                if cur_win != last_active_win {
                    last_active_win = cur_win;
                    let meta = detect_active_window_x11();
                    let is_itzam = meta
                        .app_id
                        .as_deref()
                        .is_some_and(|id| id == "itzam" || id == "org.itzam.app");
                    if !is_itzam {
                        on_signal(LinuxWatcherSignal::WindowChanged);
                    }
                }

                let current = read_primary_x11()
                    .map(|s| s.trim().to_string())
                    .filter(|s| s.chars().count() >= 2);

                match current {
                    None => {
                        if !last_primary.is_empty() {
                            last_primary.clear();
                            pending_text = None;
                            on_signal(LinuxWatcherSignal::ClearPill);
                        }
                    }
                    Some(text) if text != last_primary => match &pending_text {
                        Some((pend, since)) if pend == &text => {
                            if since.elapsed() >= Duration::from_millis(260) {
                                last_primary = text.clone();
                                pending_text = None;
                                let meta = detect_active_window_x11();
                                if meta
                                    .app_id
                                    .as_deref()
                                    .is_some_and(|id| id == "itzam" || id == "org.itzam.app")
                                {
                                    continue;
                                }
                                let is_editable = detect_linux_input_editable(meta.is_terminal);
                                on_signal(LinuxWatcherSignal::Selection(SelectionContext {
                                    text,
                                    is_editable,
                                    bounds: meta.bounds,
                                    app_id: meta.app_id,
                                    app_name: meta.app_name,
                                    window_title: meta.window_title,
                                }));
                            }
                        }
                        _ => {
                            pending_text = Some((text, Instant::now()));
                        }
                    },
                    _ => {
                        pending_text = None;
                    }
                }
            }
        })
        .map_err(|e| format!("Failed to spawn X11 selection watcher thread: {e}"))?;

    log::info!("X11 primary-selection highlight watcher started");
    Ok(())
}

fn current_x11_active_window_id() -> Option<String> {
    if command_exists("xdotool") {
        if let Some(id) = run_stdout("xdotool", &["getactivewindow"]) {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if command_exists("xprop") {
        if let Some(root) = run_stdout("xprop", &["-root", "_NET_ACTIVE_WINDOW"]) {
            return parse_xprop_active_window_id(&root);
        }
    }
    None
}

/// Parse `xdotool getmouselocation --shell` output (`X=640\nY=420\n...`).
pub(crate) fn parse_xdotool_mouse_location(output: &str) -> Option<(f64, f64)> {
    let mut x = None;
    let mut y = None;
    for line in output.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k {
                "X" => x = v.parse::<f64>().ok(),
                "Y" => y = v.parse::<f64>().ok(),
                _ => {}
            }
        }
    }
    Some((x?, y?))
}

/// Focus the Itzam Overlay window explicitly on Hyprland (needed because `no_initial_focus = true`
/// keeps the passive pill non-stealing until the user opens the Action Menu / Diff Card).
pub fn hyprland_focus_overlay() {
    if !is_hyprland_session() {
        return;
    }
    hyprland_dispatch_lua_or_legacy(
        "hl.dsp.focus({ window = \"title:^(Itzam Overlay)$\" })",
        "focuswindow",
        "title:^(Itzam Overlay)$",
    );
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
        "xfce4-terminal",
        "mate-terminal",
        "qterminal",
        "lxterminal",
        "tilix",
        "terminator",
        "sakura",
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

/// Resolve the best Hyprland anchor point `(x, y)` for the overlay:
/// - If the mouse cursor is inside `active_window_bounds` (normal mouse-drag selection),
///   anchor right next to the cursor for instant click reach.
/// - If the cursor is outside `active_window_bounds` (e.g. keyboard `Super + A` while the
///   mouse was parked on another tiled window), anchor cleanly inside the active window.
pub(crate) fn resolve_hyprland_anchor_point(
    cursor: (f64, f64),
    active_window_bounds: Option<&SelectionBounds>,
    overlay_size: (f64, f64),
) -> (f64, f64) {
    if let Some(b) = active_window_bounds {
        let cursor_inside = cursor.0 >= b.x
            && cursor.0 <= b.x + b.width
            && cursor.1 >= b.y
            && cursor.1 <= b.y + b.height;
        if !cursor_inside {
            let ax = (b.x + b.width * 0.5 - overlay_size.0 * 0.5).max(b.x + 12.0);
            let ay = (b.y + b.height * 0.62).min(b.y + b.height - overlay_size.1 - 12.0);
            return (ax, ay);
        }
    }
    cursor
}

/// Clamp an existing overlay top-left `(x, y)` inside its monitor's work area without
/// flipping or relocating it when expanding in place (pill -> menu -> submenu -> diff).
pub(crate) fn clamp_hyprland_top_left(
    origin: (f64, f64),
    monitors: &[HyprlandMonitor],
    overlay_size: (f64, f64),
) -> (i32, i32) {
    let margin = 10.0;
    let (ow, oh) = overlay_size;
    let monitor = monitors
        .iter()
        .find(|m| {
            origin.0 >= m.x
                && origin.0 <= m.x + m.width
                && origin.1 >= m.y
                && origin.1 <= m.y + m.height
        })
        .or_else(|| monitors.iter().find(|m| m.focused))
        .or_else(|| monitors.first());

    let Some(m) = monitor else {
        return (origin.0.round() as i32, origin.1.round() as i32);
    };

    let min_x = m.x + m.reserved_left + margin;
    let max_x = (m.x + m.width - m.reserved_right - ow - margin).max(min_x);
    let min_y = m.y + m.reserved_top + margin;
    let max_y = (m.y + m.height - m.reserved_bottom - oh - margin).max(min_y);

    (
        origin.0.clamp(min_x, max_x).round() as i32,
        origin.1.clamp(min_y, max_y).round() as i32,
    )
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

/// Send `CTRL+<key>` (or `CTRL+SHIFT+<key>` for terminals) on Hyprland.
/// Supports Omarchy's `o.universal_paste` + Hyprland 0.57+ Lua `hl.dsp.send_key_state` (down/up
/// split avoiding stuck keys) with a legacy `sendshortcut` fallback.
fn hyprland_send_shortcut(key: &str, address: Option<&str>, is_terminal: bool) -> bool {
    if key.eq_ignore_ascii_case("v")
        && Command::new("hyprctl")
            .args(["dispatch", "o.universal_paste"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        return true;
    }

    let lua_mods = if is_terminal { "CTRL SHIFT" } else { "CTRL" };
    let key_upper = key.to_ascii_uppercase();
    let down_expr = format!(
        "hl.dsp.send_key_state({{ mods = \"{lua_mods}\", key = \"{key_upper}\", state = \"down\" }})"
    );
    let up_expr = format!(
        "hl.dsp.send_key_state({{ mods = \"{lua_mods}\", key = \"{key_upper}\", state = \"up\" }})"
    );
    if Command::new("hyprctl")
        .args(["dispatch", &down_expr])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        thread::sleep(Duration::from_millis(45));
        let _ = Command::new("hyprctl")
            .args(["dispatch", &up_expr])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return true;
    }

    let legacy_mods = if is_terminal { "CTRL_SHIFT" } else { "CTRL" };
    let target = match address {
        Some(addr) if !addr.is_empty() => format!("address:{addr}"),
        _ => String::new(),
    };
    let arg = format!("{legacy_mods}, {key}, {target}");
    Command::new("hyprctl")
        .args(["dispatch", "sendshortcut", &arg])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn hyprland_focus_window(address: &str) {
    let lua_expr = format!("hl.dsp.focus({{ window = \"address:{address}\" }})");
    let legacy_target = format!("address:{address}");
    hyprland_dispatch_lua_or_legacy(&lua_expr, "focuswindow", &legacy_target);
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

/// Synthesize `Ctrl+V` (or `Ctrl+Shift+V` for terminals) across Linux desktops:
/// - **Wayland**: tries `wtype` (wlroots/Sway) -> `ydotool` (if daemon running) -> XDG
///   `RemoteDesktop` portal (GNOME & KDE Plasma 6 Wayland, cached persistent restore token).
/// - **X11**: uses `xdotool key --clearmodifiers`.
/// Returns `Ok(true)` if paste was synthesized, `Ok(false)` if no paste backend is available.
fn synthesize_ctrl_v(ds: DisplayServer, is_terminal: bool) -> Result<bool, String> {
    match ds {
        DisplayServer::Wayland => {
            if command_exists("wtype") {
                let args: &[&str] = if is_terminal {
                    &["-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]
                } else {
                    &["-M", "ctrl", "-k", "v", "-m", "ctrl"]
                };
                if Command::new("wtype")
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    return Ok(true);
                }
            }
            // Fallback for GNOME / KDE Plasma 6 Wayland via XDG RemoteDesktop portal
            crate::platform::linux_portal::try_portal_ctrl_v(is_terminal)
        }
        DisplayServer::X11 => {
            if !command_exists("xdotool") {
                return Ok(false);
            }
            let chord = if is_terminal { "ctrl+shift+v" } else { "ctrl+v" };
            let status = Command::new("xdotool")
                .args(["key", "--clearmodifiers", chord])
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
                    let is_terminal = is_linux_terminal_class(app_id.as_deref());
                    return ActiveWindowMeta {
                        app_id,
                        app_name,
                        window_title,
                        bounds,
                        is_terminal,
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
                    let is_terminal = is_linux_terminal_class(app_id.as_deref());
                    return ActiveWindowMeta {
                        app_id,
                        app_name,
                        window_title,
                        bounds: None,
                        is_terminal,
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
        _ => (274.0, 290.0),
    };
    position_overlay_with_size(window, bounds, None, overlay_size)
}

pub fn position_overlay_with_size(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
    anchor_cursor: Option<(f64, f64)>,
    overlay_size: (f64, f64),
) -> Result<(), String> {
    if is_hyprland_session() {
        let w = overlay_size.0.round().max(32.0) as i32;
        let h = overlay_size.1.round().max(32.0) as i32;

        // Compute target top-left:
        // - If the overlay is already open in this session (`LAST_HYPRLAND_OVERLAY_POS` is set),
        //   keep its top-left corner stationary and only clamp inward if the expanded card would
        //   overflow the monitor work area — zero jarring jumps when opening submenus or diff!
        // - Otherwise (fresh open), anchor near the opening cursor (or inside active window on Super+A).
        let monitors = run_stdout("hyprctl", &["monitors", "-j"])
            .map(|s| parse_hyprland_monitors(&s))
            .unwrap_or_default();

        let existing_pos = LAST_HYPRLAND_OVERLAY_POS.lock().ok().and_then(|g| *g);
        let target_pos = if let Some((cur_x, cur_y)) = existing_pos {
            let clamped = clamp_hyprland_top_left((cur_x as f64, cur_y as f64), &monitors, overlay_size);
            Some(clamped)
        } else {
            anchor_cursor.or_else(current_cursor_position).map(|cursor| {
                let anchor_pt = resolve_hyprland_anchor_point(cursor, bounds, overlay_size);
                compute_hyprland_overlay_position(anchor_pt, &monitors, overlay_size)
            })
        };

        if let Some((tx, ty)) = target_pos {
            let needs_move = existing_pos.is_none_or(|(px, py)| px != tx || py != ty);
            if let Ok(mut guard) = LAST_HYPRLAND_OVERLAY_POS.lock() {
                *guard = Some((tx, ty));
            }
            if needs_move {
                // Atomic single-IPC batch on Hyprland 0.57+ Lua (zero tear between resize & move)
                let lua_batch = format!(
                    "dispatch hl.dsp.window.resize({{ x = {w}, y = {h}, relative = false, window = \"title:^(Itzam Overlay)$\" }}) ; dispatch hl.dsp.window.move({{ x = {tx}, y = {ty}, relative = false, window = \"title:^(Itzam Overlay)$\" }})"
                );
                let ok = Command::new("hyprctl")
                    .args(["--batch", &lua_batch])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !ok {
                    let legacy_resize = format!("exact {w} {h},title:^(Itzam Overlay)$");
                    let legacy_move = format!("exact {tx} {ty},title:^(Itzam Overlay)$");
                    let _ = Command::new("hyprctl")
                        .args(["dispatch", "resizewindowpixel", &legacy_resize])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    let _ = Command::new("hyprctl")
                        .args(["dispatch", "movewindowpixel", &legacy_move])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            } else {
                // Top-left is already valid and inside monitor bounds — resize in place only!
                let lua_resize = format!(
                    "hl.dsp.window.resize({{ x = {w}, y = {h}, relative = false, window = \"title:^(Itzam Overlay)$\" }})"
                );
                let legacy_resize = format!("exact {w} {h},title:^(Itzam Overlay)$");
                hyprland_dispatch_lua_or_legacy(&lua_resize, "resizewindowpixel", &legacy_resize);
            }
        } else {
            let lua_resize = format!(
                "hl.dsp.window.resize({{ x = {w}, y = {h}, relative = false, window = \"title:^(Itzam Overlay)$\" }})"
            );
            let legacy_resize = format!("exact {w} {h},title:^(Itzam Overlay)$");
            hyprland_dispatch_lua_or_legacy(&lua_resize, "resizewindowpixel", &legacy_resize);
        }
        return Ok(());
    }

    if detect_display_server() == DisplayServer::X11 {
        if command_exists("xdotool") {
            if let Some((mx, my)) = run_stdout("xdotool", &["getmouselocation", "--shell"])
                .and_then(|s| parse_xdotool_mouse_location(&s))
            {
                let target_x = (mx + 12.0).round() as i32;
                let target_y = (my + 12.0).round() as i32;
                if window
                    .set_position(tauri::PhysicalPosition::new(target_x, target_y))
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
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
        let desktop = detect_desktop_environment();
        match ds {
            DisplayServer::Wayland => {
                let has_wl_clip = command_exists("wl-copy") && command_exists("wl-paste");
                if is_hyprland_session() {
                    let instructions = if has_wl_clip {
                        "Omarchy / Hyprland detected (`hyprctl` + `wl-clipboard` ready): auto-show on highlight is active, and `Super+Shift+R` triggers Itzam anywhere via Hyprland."
                    } else {
                        "Omarchy / Hyprland detected: install `wl-clipboard` (`pacman -S wl-clipboard`) to enable selection capture and silent paste."
                    };
                    return AccessibilityStatus {
                        granted: has_wl_clip,
                        platform: "linux-hyprland".into(),
                        instructions: instructions.into(),
                    };
                }

                let platform = match desktop {
                    LinuxDesktop::Gnome => "linux-gnome",
                    LinuxDesktop::Kde => "linux-kde",
                    LinuxDesktop::Sway => "linux-sway",
                    _ => "linux-wayland",
                };
                let has_wtype = command_exists("wtype");
                let instructions = match (desktop, has_wl_clip, has_wtype) {
                    (LinuxDesktop::Gnome | LinuxDesktop::Kde, true, _) => {
                        "Wayland desktop detected (`wl-clipboard` + XDG Portals + AT-SPI2 ready): global shortcuts and one-time approved auto-paste work natively via XDG Desktop Portals."
                    }
                    (_, true, true) => {
                        "Wayland detected (`wl-clipboard` + `wtype` + AT-SPI2 ready): highlight text or press your global shortcut to trigger Itzam with silent auto-paste."
                    }
                    (_, true, false) => {
                        "Wayland detected (`wl-clipboard` ready): highlight text or press your global shortcut to trigger Itzam. Uses XDG Portal paste or copies cleanly to clipboard."
                    }
                    (_, false, _) => {
                        "Wayland detected: install `wl-clipboard` (e.g. `sudo apt install wl-clipboard` or `sudo dnf install wl-clipboard`) to enable selection capture and paste."
                    }
                };

                AccessibilityStatus {
                    granted: has_wl_clip,
                    platform: platform.into(),
                    instructions: instructions.into(),
                }
            }
            DisplayServer::X11 => {
                let has_clip = command_exists("xclip") || command_exists("xsel");
                let has_xdotool = command_exists("xdotool");
                let platform = match desktop {
                    LinuxDesktop::Cinnamon => "linux-cinnamon",
                    LinuxDesktop::Xfce => "linux-xfce",
                    LinuxDesktop::Kde => "linux-kde",
                    LinuxDesktop::Gnome => "linux-gnome",
                    _ => "linux-x11",
                };
                let instructions = match (has_clip, has_xdotool) {
                    (true, true) => {
                        "X11 detected (`xclip`/`xsel` + `xdotool` + AT-SPI2 ready): auto-show on highlight, active window profiling, and silent paste are enabled."
                    }
                    (true, false) => {
                        "X11 detected (`xclip`/`xsel` ready): install `xdotool` (`sudo apt install xdotool`) for cursor positioning, active window profiling, and automatic silent paste."
                    }
                    (false, _) => {
                        "X11 detected: install `xclip` and `xdotool` (`sudo apt install xclip xdotool`) to enable selection capture and silent paste."
                    }
                };

                AccessibilityStatus {
                    granted: has_clip,
                    platform: platform.into(),
                    instructions: instructions.into(),
                }
            }
        }
    }

    fn capture_selection(&self) -> Result<Option<SelectionContext>, String> {
        let ds = detect_display_server();
        let hyprland = ds == DisplayServer::Wayland && is_hyprland_session();

        let meta = if ds == DisplayServer::Wayland {
            detect_active_window_wayland()
        } else {
            detect_active_window_x11()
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

        // Editable detection: terminals are non-editable, and on Fcitx5/Wayland (Omarchy)
        // we check live `text-input-v3` focus so static webpage selections stay read-only.
        let is_editable = detect_linux_input_editable(meta.is_terminal);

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
                synthesize_ctrl_v(ds, target.is_terminal)
            }
        } else {
            let is_term = if ds == DisplayServer::X11 {
                detect_active_window_x11().is_terminal
            } else {
                detect_active_window_wayland().is_terminal
            };
            synthesize_ctrl_v(ds, is_term)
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
    fn second_launch_defers_only_to_an_instance_that_answers() {
        let sock = std::env::temp_dir().join(format!("itzam-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        assert!(!socket_command_succeeds(&sock, "settings"), "no instance");

        let listener = UnixListener::bind(&sock).unwrap();
        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&conn).read_line(&mut line).unwrap();
            conn.write_all(b"ok\n").unwrap();
            line
        });
        assert!(socket_command_succeeds(&sock, "settings"), "running instance");
        assert_eq!(server.join().unwrap(), "settings\n");

        // The listener is gone but its socket file remains, as after a crash.
        assert!(sock.exists());
        assert!(!socket_command_succeeds(&sock, "settings"), "stale socket");
        let _ = std::fs::remove_file(&sock);
    }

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

    #[test]
    fn parses_omarchy_colors_toml_foreground() {
        let dark = r##"
mode = "dark"
background = "#0B0C16"
foreground = "#ddf7ff"
dark_foreground = "#6a6e95"
bright_foreground = "#ffffff"
"##;
        assert_eq!(parse_omarchy_foreground(dark), Some((0xdd, 0xf7, 0xff)));

        let light = r##"
mode = "light"
foreground = '#1c1e26'
"##;
        assert_eq!(parse_omarchy_foreground(light), Some((0x1c, 0x1e, 0x26)));
        assert_eq!(parse_omarchy_foreground("dark_foreground = \"#112233\""), None);
    }

    #[test]
    fn parses_fcitx5_debug_info_focus_state() {
        let webpage_readonly = r#"s "Group [wayland:] has 2 InputContext(s)\n  IC [16c6] program:google-chrome frontend:wayland_v2 cap:1072 focus:0\n  IC [67e3] program:Telegram frontend:dbus cap:e001800072 focus:0\n""#;
        assert!(!parse_fcitx5_has_focused_ic(webpage_readonly));

        let editable_input = r#"s "Group [wayland:] has 2 InputContext(s)\n  IC [16c6] program:google-chrome frontend:wayland_v2 cap:1072 focus:1\n  IC [67e3] program:Telegram frontend:dbus cap:e001800072 focus:0\n""#;
        assert!(parse_fcitx5_has_focused_ic(editable_input));
    }

    #[test]
    fn formats_shortcuts_for_hyprland_lua_and_conf() {
        assert_eq!(
            format_shortcut_for_hyprland_lua("Super+Shift+R"),
            "SUPER + SHIFT + R"
        );
        assert_eq!(
            format_shortcut_for_hyprland_lua("CommandOrControl+Shift+G"),
            "CTRL + SHIFT + G"
        );
        assert_eq!(
            format_shortcut_for_hyprland_conf("Super+Shift+R"),
            ("SUPER SHIFT".to_string(), "R".to_string())
        );
        assert_eq!(format_shortcut_display("Super+Shift+R"), "Super + Shift + R");
    }

    #[test]
    fn anchors_inside_active_window_when_cursor_is_outside() {
        let win = SelectionBounds {
            x: 1500.0,
            y: 40.0,
            width: 1400.0,
            height: 1200.0,
        };
        // Mouse inside window -> keep cursor position
        assert_eq!(
            resolve_hyprland_anchor_point((1800.0, 500.0), Some(&win), (64.0, 64.0)),
            (1800.0, 500.0)
        );
        // Mouse parked on left monitor/split while Super+A runs in right window -> anchor inside win
        let (ax, ay) = resolve_hyprland_anchor_point((200.0, 300.0), Some(&win), (64.0, 64.0));
        assert!(ax >= win.x && ax <= win.x + win.width);
        assert!(ay >= win.y && ay <= win.y + win.height);
    }

    #[test]
    fn detects_linux_desktop_environments() {
        assert_eq!(
            detect_desktop_environment_from_env(Some("abc"), None, Some("GNOME"), None),
            LinuxDesktop::Hyprland
        );
        assert_eq!(
            detect_desktop_environment_from_env(None, Some("/run/sway.sock"), None, None),
            LinuxDesktop::Sway
        );
        assert_eq!(
            detect_desktop_environment_from_env(None, None, Some("ubuntu:GNOME"), None),
            LinuxDesktop::Gnome
        );
        assert_eq!(
            detect_desktop_environment_from_env(None, None, Some("KDE"), Some("plasma")),
            LinuxDesktop::Kde
        );
        assert_eq!(
            detect_desktop_environment_from_env(None, None, Some("X-Cinnamon"), Some("cinnamon")),
            LinuxDesktop::Cinnamon
        );
        assert_eq!(
            detect_desktop_environment_from_env(None, None, Some("XFCE"), None),
            LinuxDesktop::Xfce
        );
    }

    #[test]
    fn parses_sway_tree_and_xdotool_mouse() {
        let sway = r#"{
            "nodes": [{
                "focused": false,
                "nodes": [{
                    "focused": true,
                    "app_id": "firefox",
                    "name": "Gmail — Mozilla Firefox",
                    "rect": { "x": 10, "y": 20, "width": 1200, "height": 800 }
                }]
            }]
        }"#;
        let (app_id, app_name, title, bounds) =
            parse_sway_focused_window(sway).expect("focused sway node");
        assert_eq!(app_id.as_deref(), Some("firefox"));
        assert_eq!(app_name.as_deref(), Some("firefox"));
        assert_eq!(title.as_deref(), Some("Gmail — Mozilla Firefox"));
        assert_eq!(bounds.unwrap().width, 1200.0);

        let mouse = "X=712\nY=430\nSCREEN=0\nWINDOW=12345\n";
        assert_eq!(parse_xdotool_mouse_location(mouse), Some((712.0, 430.0)));
    }
}
