//! Cross-desktop Linux Wayland/X11 integrations via native D-Bus (`zbus`):
//! - **XDG Desktop Portal `GlobalShortcuts`**: native global hotkeys on GNOME 48+, KDE Plasma 6,
//!   and other portal-enabled Wayland compositors without compositor-specific config files.
//! - **XDG Desktop Portal `RemoteDesktop`**: persistent-token keyboard synthesis (`Ctrl+V` /
//!   `Ctrl+Shift+V`) on GNOME & KDE Wayland where `wtype` / `hyprctl` are unavailable.
//! - **AT-SPI2 Accessibility Focus Watcher**: 0%-idle-CPU D-Bus listener that tracks whether the
//!   currently focused UI element is editable across GNOME, KDE, Cinnamon (Linux Mint), XFCE,
//!   Chrome, Firefox, and Electron so selecting static webpage text never auto-pops the HUD.

use futures_util::StreamExt;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MessageStream};

/// Cached AT-SPI2 focus state: `0 = unknown / AT-SPI2 inactive`, `1 = read-only`, `2 = editable`.
static ATSPI_EDITABLE_STATE: AtomicU8 = AtomicU8::new(0);

/// Returns `Some(true)` / `Some(false)` when the AT-SPI2 accessibility watcher has observed
/// focus events in the current session, or `None` if AT-SPI2 is inactive/unavailable.
pub fn last_atspi_editable_state() -> Option<bool> {
    match ATSPI_EDITABLE_STATE.load(Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Convert an Itzam shortcut string (e.g. `"Super+Shift+R"`, `"CommandOrControl+Shift+G"`)
/// into the freedesktop XDG `GlobalShortcuts` `preferred_trigger` format
/// (e.g. `"<Super><Shift>r"`, `"<Control><Shift>g"`).
pub(crate) fn format_shortcut_for_xdg_portal(shortcut: &str) -> String {
    let tokens: Vec<&str> = shortcut
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return "<Control><Shift>g".to_string();
    }

    let mut out = String::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        let is_last = idx + 1 == tokens.len();
        if !is_last {
            match lower.as_str() {
                "super" | "meta" | "cmd" | "command" => out.push_str("<Super>"),
                "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => {
                    out.push_str("<Control>")
                }
                "shift" => out.push_str("<Shift>"),
                "alt" | "option" => out.push_str("<Alt>"),
                _ => {
                    out.push('<');
                    out.push_str(tok);
                    out.push('>');
                }
            }
        } else {
            let keysym = match lower.as_str() {
                "space" => "space".to_string(),
                "enter" | "return" => "Return".to_string(),
                "tab" => "Tab".to_string(),
                "backspace" => "BackSpace".to_string(),
                "escape" | "esc" => "Escape".to_string(),
                "up" => "Up".to_string(),
                "down" => "Down".to_string(),
                "left" => "Left".to_string(),
                "right" => "Right".to_string(),
                f if f.starts_with('f') && f[1..].parse::<u8>().is_ok() => f.to_ascii_uppercase(),
                other => other.to_string(),
            };
            out.push_str(&keysym);
        }
    }
    out
}

// AT-SPI2 role & state constants (from `atspi-constants.h`)
const ATSPI_ROLE_PASSWORD_TEXT: u32 = 39;
const ATSPI_ROLE_SPIN_BUTTON: u32 = 53;
const ATSPI_ROLE_TERMINAL: u32 = 60;
const ATSPI_ROLE_TEXT: u32 = 61;
const ATSPI_ROLE_PARAGRAPH: u32 = 73;
const ATSPI_ROLE_ENTRY: u32 = 79;
const ATSPI_ROLE_DOCUMENT_TEXT: u32 = 82;

const ATSPI_STATE_EDITABLE_BIT: u32 = 10; // word 0, bit 10
const ATSPI_STATE_READ_ONLY_BIT: u32 = 41; // word 1, bit 9

fn atspi_has_state(states: &[u32], bit: u32) -> bool {
    let word = (bit / 32) as usize;
    let offset = bit % 32;
    states
        .get(word)
        .is_some_and(|w| (w & (1u32 << offset)) != 0)
}

/// Classify whether a focused AT-SPI2 accessible object is an editable text input.
pub(crate) fn classify_atspi_focus(role: u32, states: &[u32]) -> bool {
    if role == ATSPI_ROLE_TERMINAL {
        return false;
    }
    if atspi_has_state(states, ATSPI_STATE_READ_ONLY_BIT) {
        return false;
    }
    if atspi_has_state(states, ATSPI_STATE_EDITABLE_BIT) {
        return true;
    }
    matches!(
        role,
        ATSPI_ROLE_ENTRY | ATSPI_ROLE_PASSWORD_TEXT | ATSPI_ROLE_SPIN_BUTTON
    ) || matches!(
        role,
        ATSPI_ROLE_TEXT | ATSPI_ROLE_PARAGRAPH | ATSPI_ROLE_DOCUMENT_TEXT
    ) && atspi_has_state(states, ATSPI_STATE_EDITABLE_BIT)
}

/// Spawn a 0%-idle-CPU AT-SPI2 D-Bus focus watcher that works across GNOME, KDE, Cinnamon
/// (Linux Mint), XFCE, and Wayland compositors.
pub fn start_atspi_focus_watcher() {
    std::thread::Builder::new()
        .name("itzam-atspi-watcher".into())
        .spawn(|| {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                if let Err(err) = run_atspi_focus_loop().await {
                    log::debug!("AT-SPI2 focus watcher inactive: {err}");
                }
            });
        })
        .ok();
}

async fn resolve_atspi_bus_address() -> Result<String, String> {
    if let Ok(addr) = std::env::var("AT_SPI_BUS_ADDRESS") {
        if !addr.trim().is_empty() {
            return Ok(addr);
        }
    }
    let session = Connection::session()
        .await
        .map_err(|e| format!("session D-Bus unavailable: {e}"))?;
    let reply = session
        .call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await
        .map_err(|e| format!("org.a11y.Bus.GetAddress failed: {e}"))?;
    let addr: String = reply
        .body()
        .deserialize()
        .map_err(|e| format!("invalid AT-SPI2 bus address: {e}"))?;
    if addr.trim().is_empty() {
        return Err("empty AT-SPI2 bus address".into());
    }
    Ok(addr)
}

async fn run_atspi_focus_loop() -> Result<(), String> {
    let addr = resolve_atspi_bus_address().await?;
    let a11y_conn = zbus::connection::Builder::address(addr.as_str())
        .map_err(|e| format!("invalid AT-SPI2 address: {e}"))?
        .build()
        .await
        .map_err(|e| format!("AT-SPI2 connect failed: {e}"))?;

    // Register for focus state-change events on the AT-SPI2 registry
    let _ = a11y_conn
        .call_method(
            Some("org.a11y.atspi.Registry"),
            "/org/a11y/atspi/registry/events",
            Some("org.a11y.atspi.Registry"),
            "RegisterEvent",
            &("object:state-changed:focused",),
        )
        .await;

    let match_rule =
        "type='signal',interface='org.a11y.atspi.Event.Object',member='StateChanged'";
    a11y_conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
            &(match_rule,),
        )
        .await
        .map_err(|e| format!("AT-SPI2 AddMatch failed: {e}"))?;

    log::info!("AT-SPI2 universal focus watcher connected");

    let mut stream = MessageStream::from(&a11y_conn);
    while let Some(msg_res) = stream.next().await {
        let Ok(msg) = msg_res else {
            continue;
        };
        let hdr = msg.header();
        let is_state_changed = hdr
            .interface()
            .is_some_and(|i| i.as_str() == "org.a11y.atspi.Event.Object")
            && hdr.member().is_some_and(|m| m.as_str() == "StateChanged");
        if !is_state_changed {
            continue;
        }

        // AT-SPI2 Event.Object.StateChanged signature: (s, i, i, v, a{sv})
        let Ok((detail, detail1, _detail2, _any, _props)) =
            msg.body()
                .deserialize::<(String, i32, i32, OwnedValue, HashMap<String, OwnedValue>)>()
        else {
            continue;
        };
        if detail != "focused" || detail1 != 1 {
            continue;
        }

        let Some(sender) = hdr.sender().map(|s| s.as_str().to_string()) else {
            continue;
        };
        let Some(path) = hdr.path().map(|p| p.as_str().to_string()) else {
            continue;
        };

        // Ignore focus events from Itzam's own windows
        if sender.is_empty() || path.is_empty() {
            continue;
        }

        let role_res = a11y_conn
            .call_method(
                Some(sender.as_str()),
                path.as_str(),
                Some("org.a11y.atspi.Accessible"),
                "GetRole",
                &(),
            )
            .await;
        let state_res = a11y_conn
            .call_method(
                Some(sender.as_str()),
                path.as_str(),
                Some("org.a11y.atspi.Accessible"),
                "GetState",
                &(),
            )
            .await;

        if let (Ok(role_msg), Ok(state_msg)) = (role_res, state_res) {
            if let (Ok(role), Ok(states)) = (
                role_msg.body().deserialize::<u32>(),
                state_msg.body().deserialize::<Vec<u32>>(),
            ) {
                let editable = classify_atspi_focus(role, &states);
                ATSPI_EDITABLE_STATE.store(if editable { 2 } else { 1 }, Ordering::Relaxed);
            }
        }
    }

    Ok(())
}

/// Normalize a D-Bus unique sender name (`:1.234`) into the portal request path component (`1_234`).
fn portal_sender_segment(conn: &Connection) -> Result<String, String> {
    let unique = conn
        .unique_name()
        .ok_or_else(|| "D-Bus connection has no unique name".to_string())?;
    Ok(unique.as_str().trim_start_matches(':').replace('.', "_"))
}

fn portal_request_path(conn: &Connection, handle_token: &str) -> Result<String, String> {
    let sender = portal_sender_segment(conn)?;
    Ok(format!(
        "/org/freedesktop/portal/desktop/request/{sender}/{handle_token}"
    ))
}

/// Wait for an XDG Portal `org.freedesktop.portal.Request::Response` signal at `request_path`.
async fn await_portal_response(
    stream: &mut MessageStream,
    request_path: &str,
    timeout: Duration,
) -> Result<(u32, HashMap<String, OwnedValue>), String> {
    let fut = async {
        while let Some(msg_res) = stream.next().await {
            let Ok(msg) = msg_res else {
                continue;
            };
            let hdr = msg.header();
            if hdr.path().is_some_and(|p| p.as_str() == request_path)
                && hdr
                    .interface()
                    .is_some_and(|i| i.as_str() == "org.freedesktop.portal.Request")
                && hdr.member().is_some_and(|m| m.as_str() == "Response")
            {
                return msg
                    .body()
                    .deserialize::<(u32, HashMap<String, OwnedValue>)>()
                    .map_err(|e| format!("Failed to decode portal Response: {e}"));
            }
        }
        Err("D-Bus stream closed before portal Response".into())
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| format!("Timed out waiting for portal Response at {request_path}"))?
}

/// Subscribe to XDG Desktop Portal `GlobalShortcuts` on Wayland desktops (GNOME 48+, KDE Plasma 6)
/// so the user gets native OS-managed global hotkeys without compositor config files.
pub fn start_global_shortcuts_portal(
    preferred_shortcut: String,
    on_trigger: Arc<dyn Fn() + Send + Sync + 'static>,
) {
    std::thread::Builder::new()
        .name("itzam-xdg-global-shortcuts".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                if let Err(err) =
                    run_global_shortcuts_portal(&preferred_shortcut, on_trigger).await
                {
                    log::debug!("XDG GlobalShortcuts portal unavailable: {err}");
                }
            });
        })
        .ok();
}

async fn run_global_shortcuts_portal(
    preferred_shortcut: &str,
    on_trigger: Arc<dyn Fn() + Send + Sync + 'static>,
) -> Result<(), String> {
    let conn = Connection::session()
        .await
        .map_err(|e| format!("session D-Bus unavailable: {e}"))?;

    // Subscribe to portal Request::Response and GlobalShortcuts::Activated BEFORE issuing calls
    for rule in [
        "type='signal',interface='org.freedesktop.portal.Request',member='Response'",
        "type='signal',interface='org.freedesktop.portal.GlobalShortcuts',member='Activated'",
    ] {
        conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
            &(rule,),
        )
        .await
        .map_err(|e| format!("AddMatch failed: {e}"))?;
    }

    let mut stream = MessageStream::from(&conn);

    // 1. CreateSession
    let token_create = format!("itzam_gs_create_{}", std::process::id());
    let session_token = format!("itzam_gs_session_{}", std::process::id());
    let req_create = portal_request_path(&conn, &token_create)?;

    let mut create_opts: HashMap<&str, Value<'_>> = HashMap::new();
    create_opts.insert("handle_token", Value::from(token_create.as_str()));
    create_opts.insert("session_handle_token", Value::from(session_token.as_str()));

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.GlobalShortcuts"),
        "CreateSession",
        &(create_opts,),
    )
    .await
    .map_err(|e| format!("GlobalShortcuts.CreateSession failed: {e}"))?;

    let (code, results) =
        await_portal_response(&mut stream, &req_create, Duration::from_secs(5)).await?;
    if code != 0 {
        return Err(format!("GlobalShortcuts.CreateSession declined (code {code})"));
    }

    let session_handle: String = results
        .get("session_handle")
        .and_then(|v| v.downcast_ref::<String>().ok())
        .or_else(|| {
            results
                .get("session_handle")
                .and_then(|v| v.downcast_ref::<ObjectPath<'_>>().ok())
                .map(|p| p.as_str().to_string())
        })
        .ok_or_else(|| "CreateSession response missing session_handle".to_string())?;

    // 2. BindShortcuts
    let token_bind = format!("itzam_gs_bind_{}", std::process::id());
    let req_bind = portal_request_path(&conn, &token_bind)?;
    let xdg_trigger = format_shortcut_for_xdg_portal(preferred_shortcut);

    let mut shortcut_props: HashMap<&str, Value<'_>> = HashMap::new();
    shortcut_props.insert("description", Value::from("Open Itzam Writing Assistant"));
    shortcut_props.insert("preferred_trigger", Value::from(xdg_trigger.as_str()));
    let shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)> = vec![("itzam-trigger", shortcut_props)];

    let mut bind_opts: HashMap<&str, Value<'_>> = HashMap::new();
    bind_opts.insert("handle_token", Value::from(token_bind.as_str()));

    let session_obj = OwnedObjectPath::try_from(session_handle.as_str())
        .map_err(|e| format!("invalid session_handle path: {e}"))?;

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.GlobalShortcuts"),
        "BindShortcuts",
        &(session_obj, shortcuts, "", bind_opts),
    )
    .await
    .map_err(|e| format!("GlobalShortcuts.BindShortcuts failed: {e}"))?;

    let (bind_code, _) =
        await_portal_response(&mut stream, &req_bind, Duration::from_secs(30)).await?;
    if bind_code != 0 {
        return Err(format!("GlobalShortcuts.BindShortcuts declined (code {bind_code})"));
    }

    log::info!(
        "XDG GlobalShortcuts portal active (preferred trigger: {xdg_trigger})"
    );

    // 3. Listen for Activated signals
    while let Some(msg_res) = stream.next().await {
        let Ok(msg) = msg_res else {
            continue;
        };
        let hdr = msg.header();
        let is_activated = hdr
            .interface()
            .is_some_and(|i| i.as_str() == "org.freedesktop.portal.GlobalShortcuts")
            && hdr.member().is_some_and(|m| m.as_str() == "Activated");
        if !is_activated {
            continue;
        }
        if let Ok((_sess, shortcut_id, _timestamp, _opts)) =
            msg.body()
                .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
        {
            if shortcut_id == "itzam-trigger" {
                on_trigger();
            }
        }
    }

    Ok(())
}

// ============================================================================
// XDG RemoteDesktop Portal (GNOME / KDE Wayland paste fallback)
// ============================================================================

struct PortalPasteSession {
    conn: Connection,
    session_path: OwnedObjectPath,
}

static PORTAL_PASTE_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static PORTAL_PASTE_SESSION: OnceLock<Mutex<Option<PortalPasteSession>>> = OnceLock::new();

fn portal_restore_token_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))?;
    Some(base.join("itzam").join("portal-restore-token"))
}

fn read_restore_token() -> Option<String> {
    let path = portal_restore_token_path()?;
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn write_restore_token(token: &str) {
    if let Some(path) = portal_restore_token_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, token);
    }
}

/// Synthesize `Ctrl+V` (or `Ctrl+Shift+V` for terminals) via the XDG `RemoteDesktop` portal.
/// Used on GNOME Wayland and KDE Plasma 6 Wayland where `wtype` / `hyprctl` are unavailable.
/// Caches the session and persists the restore token so the user only approves access once.
pub fn try_portal_ctrl_v(is_terminal: bool) -> Result<bool, String> {
    let rt = PORTAL_PASTE_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("portal tokio runtime")
    });
    let cache = PORTAL_PASTE_SESSION.get_or_init(|| Mutex::new(None));
    let mut guard = cache
        .lock()
        .map_err(|_| "portal paste session lock poisoned".to_string())?;

    rt.block_on(async {
        if guard.is_none() {
            match open_remote_desktop_session().await {
                Ok(sess) => *guard = Some(sess),
                Err(err) => {
                    log::debug!("XDG RemoteDesktop portal session unavailable: {err}");
                    return Ok(false);
                }
            }
        }

        if let Some(ref sess) = *guard {
            if send_portal_paste_keys(sess, is_terminal).await.is_ok() {
                return Ok(true);
            }
        }

        // Session may have been closed by compositor; clear cache and return false cleanly
        *guard = None;
        Ok(false)
    })
}

async fn open_remote_desktop_session() -> Result<PortalPasteSession, String> {
    let conn = Connection::session()
        .await
        .map_err(|e| format!("session D-Bus unavailable: {e}"))?;

    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "AddMatch",
        &("type='signal',interface='org.freedesktop.portal.Request',member='Response'",),
    )
    .await
    .map_err(|e| format!("AddMatch failed: {e}"))?;

    let mut stream = MessageStream::from(&conn);

    // 1. CreateSession
    let t_create = format!("itzam_rd_create_{}", std::process::id());
    let s_tok = format!("itzam_rd_sess_{}", std::process::id());
    let req_create = portal_request_path(&conn, &t_create)?;
    let mut create_opts: HashMap<&str, Value<'_>> = HashMap::new();
    create_opts.insert("handle_token", Value::from(t_create.as_str()));
    create_opts.insert("session_handle_token", Value::from(s_tok.as_str()));

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.RemoteDesktop"),
        "CreateSession",
        &(create_opts,),
    )
    .await
    .map_err(|e| format!("RemoteDesktop.CreateSession failed: {e}"))?;

    let (code, res) =
        await_portal_response(&mut stream, &req_create, Duration::from_secs(5)).await?;
    if code != 0 {
        return Err(format!("RemoteDesktop.CreateSession failed ({code})"));
    }
    let session_str: String = res
        .get("session_handle")
        .and_then(|v| v.downcast_ref::<String>().ok())
        .or_else(|| {
            res.get("session_handle")
                .and_then(|v| v.downcast_ref::<ObjectPath<'_>>().ok())
                .map(|p| p.as_str().to_string())
        })
        .ok_or_else(|| "RemoteDesktop missing session_handle".to_string())?;
    let session_path = OwnedObjectPath::try_from(session_str.as_str())
        .map_err(|e| format!("invalid RemoteDesktop session path: {e}"))?;

    // 2. SelectDevices (keyboard = 1, persist_mode = 2 = until explicitly revoked)
    let t_select = format!("itzam_rd_select_{}", std::process::id());
    let req_select = portal_request_path(&conn, &t_select)?;
    let restore = read_restore_token();
    let mut select_opts: HashMap<&str, Value<'_>> = HashMap::new();
    select_opts.insert("handle_token", Value::from(t_select.as_str()));
    select_opts.insert("types", Value::from(1u32)); // KEYBOARD
    select_opts.insert("persist_mode", Value::from(2u32));
    if let Some(ref tok) = restore {
        select_opts.insert("restore_token", Value::from(tok.as_str()));
    }

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.RemoteDesktop"),
        "SelectDevices",
        &(session_path.clone(), select_opts),
    )
    .await
    .map_err(|e| format!("RemoteDesktop.SelectDevices failed: {e}"))?;

    let (sel_code, _) =
        await_portal_response(&mut stream, &req_select, Duration::from_secs(5)).await?;
    if sel_code != 0 {
        return Err(format!("RemoteDesktop.SelectDevices declined ({sel_code})"));
    }

    // 3. Start (may prompt once if no valid restore token exists)
    let t_start = format!("itzam_rd_start_{}", std::process::id());
    let req_start = portal_request_path(&conn, &t_start)?;
    let mut start_opts: HashMap<&str, Value<'_>> = HashMap::new();
    start_opts.insert("handle_token", Value::from(t_start.as_str()));

    conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.RemoteDesktop"),
        "Start",
        &(session_path.clone(), "", start_opts),
    )
    .await
    .map_err(|e| format!("RemoteDesktop.Start failed: {e}"))?;

    let (start_code, start_res) =
        await_portal_response(&mut stream, &req_start, Duration::from_secs(20)).await?;
    if start_code != 0 {
        return Err(format!("RemoteDesktop.Start cancelled ({start_code})"));
    }

    if let Some(tok) = start_res
        .get("restore_token")
        .and_then(|v| v.downcast_ref::<String>().ok())
    {
        write_restore_token(&tok);
    }

    Ok(PortalPasteSession { conn, session_path })
}

async fn send_portal_keysym(
    sess: &PortalPasteSession,
    keysym: i32,
    state: u32,
) -> Result<(), String> {
    let empty_opts: HashMap<&str, Value<'_>> = HashMap::new();
    sess.conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.RemoteDesktop"),
            "NotifyKeyboardKeysym",
            &(sess.session_path.clone(), empty_opts, keysym, state),
        )
        .await
        .map_err(|e| format!("NotifyKeyboardKeysym failed: {e}"))?;
    Ok(())
}

async fn send_portal_paste_keys(
    sess: &PortalPasteSession,
    is_terminal: bool,
) -> Result<(), String> {
    const XK_CONTROL_L: i32 = 0xffe3;
    const XK_SHIFT_L: i32 = 0xffe1;
    const XK_V: i32 = 0x0076;

    send_portal_keysym(sess, XK_CONTROL_L, 1).await?;
    if is_terminal {
        send_portal_keysym(sess, XK_SHIFT_L, 1).await?;
    }
    send_portal_keysym(sess, XK_V, 1).await?;
    tokio::time::sleep(Duration::from_millis(25)).await;
    send_portal_keysym(sess, XK_V, 0).await?;
    if is_terminal {
        send_portal_keysym(sess, XK_SHIFT_L, 0).await?;
    }
    send_portal_keysym(sess, XK_CONTROL_L, 0).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_shortcuts_for_xdg_portal() {
        assert_eq!(
            format_shortcut_for_xdg_portal("Super+Shift+R"),
            "<Super><Shift>r"
        );
        assert_eq!(
            format_shortcut_for_xdg_portal("CommandOrControl+Shift+G"),
            "<Control><Shift>g"
        );
        assert_eq!(
            format_shortcut_for_xdg_portal("Alt+Space"),
            "<Alt>space"
        );
        assert_eq!(
            format_shortcut_for_xdg_portal("Ctrl+F10"),
            "<Control>F10"
        );
    }

    #[test]
    fn classifies_atspi_editable_and_readonly_roles() {
        let editable_bit = 1u32 << ATSPI_STATE_EDITABLE_BIT;
        let readonly_bit = 1u32 << (ATSPI_STATE_READ_ONLY_BIT - 32);

        // Plain webpage text (not editable)
        assert!(!classify_atspi_focus(ATSPI_ROLE_PARAGRAPH, &[0, 0]));
        // Contenteditable div / textarea / document editor
        assert!(classify_atspi_focus(ATSPI_ROLE_PARAGRAPH, &[editable_bit, 0]));
        assert!(classify_atspi_focus(ATSPI_ROLE_TEXT, &[editable_bit, 0]));
        // Native Entry / Password field
        assert!(classify_atspi_focus(ATSPI_ROLE_ENTRY, &[0, 0]));
        assert!(classify_atspi_focus(ATSPI_ROLE_PASSWORD_TEXT, &[0, 0]));
        // Read-only entry stays read-only
        assert!(!classify_atspi_focus(ATSPI_ROLE_ENTRY, &[editable_bit, readonly_bit]));
        // Terminal always treated as non-editable for safe read-only defaults
        assert!(!classify_atspi_focus(ATSPI_ROLE_TERMINAL, &[editable_bit, 0]));
    }
}
