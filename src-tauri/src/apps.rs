use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Platform app identifier: macOS bundle ID (`com.google.Chrome`), Linux WM class (`chromium`),
    /// or Windows executable name (`chrome.exe`).
    pub id: String,
    /// Human-friendly display name (`Google Chrome`, `WhatsApp`, `Slack`).
    pub name: String,
    /// Base64 data URL (`data:image/png;base64,...` or `data:image/svg+xml;base64,...`) when available.
    pub icon_data_url: Option<String>,
    /// Suggested category for 1-click category filtering (`mail`, `messaging`, `ai`, `coding`, `docs`, `browsers`, `terminal`).
    pub category: Option<String>,
}

/// Classify an app into a helpful Superwhisper-style category using its ID and display name.
pub(crate) fn infer_app_category(id: &str, name: &str) -> Option<String> {
    let hay = format!("{} {}", id.to_ascii_lowercase(), name.to_ascii_lowercase());
    let matches_any = |keys: &[&str]| keys.iter().any(|k| hay.contains(k));

    if matches_any(&[
        "whatsapp", "slack", "discord", "telegram", "mobilesms", "messages", "signal", "ferdium",
        "beeper", "teams", "zoom",
    ]) {
        return Some("messaging".into());
    }
    if matches_any(&[
        "com.apple.mail", "superhuman", "outlook", "thunderbird", "spark", "mimestream",
        "airmail", "mailmate", "canary",
    ]) {
        return Some("mail".into());
    }
    if matches_any(&[
        "chatgpt", "claude", "perplexity", "lmstudio", "lm studio", "ollama", "jan", "copilot",
    ]) {
        return Some("ai".into());
    }
    if matches_any(&[
        "vscode", "visual studio code", "cursor", "zed", "xcode", "jetbrains", "intellij",
        "webstorm", "pycharm", "rustrover", "neovim", "sublime", "windsurf", "antigravity",
    ]) {
        return Some("coding".into());
    }
    if matches_any(&[
        "ghostty", "terminal", "iterm", "warp", "alacritty", "kitty", "wezterm", "hyper", "foot",
        "rio", "herdr",
    ]) {
        return Some("terminal".into());
    }
    if matches_any(&[
        "chrome", "safari", "firefox", "arc", "brave", "edge", "opera", "vivaldi", "zen",
        "chromium", "orion", "helium",
    ]) {
        return Some("browsers".into());
    }
    if matches_any(&[
        "notes", "obsidian", "notion", "linear", "pages", "word", "textedit", "stickies", "bear",
        "craft", "ulysses", "typora", "logseq", "libreoffice",
    ]) {
        return Some("docs".into());
    }
    if matches_any(&[
        "figma", "sketch", "canva", "pixelmator", "photoshop", "illustrator", "affinity",
        "blender", "framer", "penpot",
    ]) {
        return Some("design".into());
    }
    if matches_any(&[
        "twitter", "bluesky", "mastodon", "reddit", "linkedin", "instagram", "facebook",
        "threads", "ivory",
    ]) {
        return Some("social".into());
    }
    None
}

/// Discover installed applications on the current OS with their native icons.
pub fn discover_installed_apps() -> Vec<InstalledApp> {
    #[cfg(target_os = "macos")]
    let raw = macos_impl::scan_macos_apps();

    #[cfg(target_os = "linux")]
    let raw = linux_impl::scan_linux_apps();

    #[cfg(target_os = "windows")]
    let raw = windows_impl::scan_windows_apps();

    // Deduplicate by lowercase id, preferring entries that have an icon, and sort by display name.
    let mut map: BTreeMap<String, InstalledApp> = BTreeMap::new();
    for app in raw {
        let key = app.id.to_ascii_lowercase();
        if key.is_empty() || key == "org.itzam.app" {
            continue;
        }
        match map.get(&key) {
            Some(existing) if existing.icon_data_url.is_some() => {}
            _ => {
                map.insert(key, app);
            }
        }
    }

    let mut list: Vec<InstalledApp> = map.into_values().collect();
    list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    list
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use super::{base64_encode, infer_app_category, InstalledApp};
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::fs;
    use std::path::{Path, PathBuf};

    type ObjcId = *mut c_void;
    type ObjcClass = *mut c_void;
    type ObjcSel = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        origin: NSPoint,
        size: NSSize,
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> ObjcClass;
        fn sel_registerName(name: *const c_char) -> ObjcSel;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    unsafe fn cls(name: &str) -> ObjcClass {
        let c = CString::new(name).unwrap();
        objc_getClass(c.as_ptr())
    }

    unsafe fn sel(name: &str) -> ObjcSel {
        let c = CString::new(name).unwrap();
        sel_registerName(c.as_ptr())
    }

    unsafe fn msg_id0(obj: ObjcId, s: ObjcSel) -> ObjcId {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> ObjcId =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s)
    }

    unsafe fn msg_id1(obj: ObjcId, s: ObjcSel, a1: ObjcId) -> ObjcId {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId) -> ObjcId =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s, a1)
    }

    unsafe fn msg_id2_usize_id(obj: ObjcId, s: ObjcSel, a1: usize, a2: ObjcId) -> ObjcId {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel, usize, ObjcId) -> ObjcId =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s, a1, a2)
    }

    unsafe fn msg_usize0(obj: ObjcId, s: ObjcSel) -> usize {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> usize =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s)
    }

    unsafe fn msg_ptr0(obj: ObjcId, s: ObjcSel) -> *const c_void {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel) -> *const c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s)
    }

    unsafe fn msg_void0(obj: ObjcId, s: ObjcSel) {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel) =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s)
    }

    unsafe fn msg_void1_id(obj: ObjcId, s: ObjcSel, a1: ObjcId) {
        let f: unsafe extern "C" fn(ObjcId, ObjcSel, ObjcId) =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(obj, s, a1)
    }

    unsafe fn nsstring(s: &str) -> ObjcId {
        let c = CString::new(s).unwrap_or_default();
        let f: unsafe extern "C" fn(ObjcId, ObjcSel, *const c_char) -> ObjcId =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(cls("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
    }

    unsafe fn nsstring_to_rust(obj: ObjcId) -> Option<String> {
        if obj.is_null() {
            return None;
        }
        let ptr = msg_ptr0(obj, sel("UTF8String")) as *const c_char;
        if ptr.is_null() {
            return None;
        }
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }

    fn collect_app_bundles(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth == 0 || !dir.exists() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("app") {
                out.push(path);
            } else if depth > 1 && path.is_dir() {
                collect_app_bundles(&path, depth - 1, out);
            }
        }
    }

    /// Render a macOS `.app` bundle's native icon to a crisp 64x64 (2x Retina) PNG data URL
    /// using an offscreen `NSBitmapImageRep` + thread-local `NSGraphicsContext` (safe off main thread).
    unsafe fn extract_app_icon_png(ws: ObjcId, app_path: &str) -> Option<String> {
        let ns_path = nsstring(app_path);
        if ns_path.is_null() {
            return None;
        }
        let icon = msg_id1(ws, sel("iconForFile:"), ns_path);
        if icon.is_null() {
            return None;
        }

        const PX: isize = 64;
        let rep_alloc = msg_id0(cls("NSBitmapImageRep"), sel("alloc"));
        if rep_alloc.is_null() {
            return None;
        }

        let color_space = nsstring("NSCalibratedRGBColorSpace");
        let f_init_rep: unsafe extern "C" fn(
            ObjcId,
            ObjcSel,
            *mut *mut u8,
            isize,
            isize,
            isize,
            isize,
            u8,
            u8,
            ObjcId,
            isize,
            isize,
        ) -> ObjcId = std::mem::transmute(objc_msgSend as *const c_void);

        let rep = f_init_rep(
            rep_alloc,
            sel("initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bytesPerRow:bitsPerPixel:"),
            std::ptr::null_mut(),
            PX,
            PX,
            8,
            4,
            1, // hasAlpha = YES
            0, // isPlanar = NO
            color_space,
            0,
            0,
        );
        if rep.is_null() {
            return None;
        }

        let ctx_cls = cls("NSGraphicsContext");
        let ctx = msg_id1(ctx_cls, sel("graphicsContextWithBitmapImageRep:"), rep);
        if ctx.is_null() {
            msg_void0(rep, sel("release"));
            return None;
        }

        msg_void0(ctx_cls, sel("saveGraphicsState"));
        msg_void1_id(ctx_cls, sel("setCurrentContext:"), ctx);

        let dst = NSRect {
            origin: NSPoint { x: 0.0, y: 0.0 },
            size: NSSize {
                width: PX as f64,
                height: PX as f64,
            },
        };
        let zero = NSRect {
            origin: NSPoint { x: 0.0, y: 0.0 },
            size: NSSize {
                width: 0.0,
                height: 0.0,
            },
        };
        let f_draw: unsafe extern "C" fn(ObjcId, ObjcSel, NSRect, NSRect, usize, f64) =
            std::mem::transmute(objc_msgSend as *const c_void);
        // NSCompositingOperationSourceOver = 2
        f_draw(
            icon,
            sel("drawInRect:fromRect:operation:fraction:"),
            dst,
            zero,
            2,
            1.0,
        );

        msg_void0(ctx, sel("flushGraphics"));
        msg_void0(ctx_cls, sel("restoreGraphicsState"));

        // NSBitmapImageFileTypePNG = 4
        let empty_dict = msg_id0(cls("NSDictionary"), sel("dictionary"));
        let png_data = msg_id2_usize_id(
            rep,
            sel("representationUsingType:properties:"),
            4,
            empty_dict,
        );
        msg_void0(rep, sel("release"));
        if png_data.is_null() {
            return None;
        }

        let len = msg_usize0(png_data, sel("length"));
        let bytes_ptr = msg_ptr0(png_data, sel("bytes")) as *const u8;
        if len == 0 || bytes_ptr.is_null() || len > 256 * 1024 {
            return None;
        }
        let slice = std::slice::from_raw_parts(bytes_ptr, len);
        Some(format!("data:image/png;base64,{}", base64_encode(slice)))
    }

    pub fn scan_macos_apps() -> Vec<InstalledApp> {
        let mut bundles = Vec::new();
        collect_app_bundles(Path::new("/Applications"), 2, &mut bundles);
        collect_app_bundles(Path::new("/System/Applications"), 2, &mut bundles);
        if let Some(home) = dirs::home_dir() {
            collect_app_bundles(&home.join("Applications"), 2, &mut bundles);
        }

        let mut results = Vec::with_capacity(bundles.len());
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let ws = msg_id0(cls("NSWorkspace"), sel("sharedWorkspace"));
            let dict_cls = cls("NSDictionary");
            let k_bundle_id = nsstring("CFBundleIdentifier");
            let k_display_name = nsstring("CFBundleDisplayName");
            let k_name = nsstring("CFBundleName");

            for app_path in bundles {
                let inner_pool = objc_autoreleasePoolPush();
                let plist_path = app_path.join("Contents/Info.plist");
                if let Some(plist_str) = plist_path.to_str() {
                    let ns_plist = nsstring(plist_str);
                    let dict = msg_id1(dict_cls, sel("dictionaryWithContentsOfFile:"), ns_plist);
                    if !dict.is_null() {
                        let id = nsstring_to_rust(msg_id1(dict, sel("objectForKey:"), k_bundle_id));
                        let display = nsstring_to_rust(msg_id1(dict, sel("objectForKey:"), k_display_name))
                            .or_else(|| nsstring_to_rust(msg_id1(dict, sel("objectForKey:"), k_name)))
                            .or_else(|| {
                                app_path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .map(String::from)
                            });

                        if let (Some(id), Some(name)) = (id, display) {
                            let icon_data_url = app_path
                                .to_str()
                                .and_then(|p| extract_app_icon_png(ws, p));
                            let category = infer_app_category(&id, &name);
                            results.push(InstalledApp {
                                id,
                                name,
                                icon_data_url,
                                category,
                            });
                        }
                    }
                }
                objc_autoreleasePoolPop(inner_pool);
            }

            objc_autoreleasePoolPop(pool);
        }
        results
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use super::{base64_encode, infer_app_category, InstalledApp};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn resolve_linux_icon(icon_name: &str) -> Option<String> {
        let trimmed = icon_name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let direct = PathBuf::from(trimmed);
        let candidate = if direct.is_absolute() && direct.exists() {
            Some(direct)
        } else {
            let search_paths = [
                format!("/usr/share/icons/hicolor/48x48/apps/{trimmed}.png"),
                format!("/usr/share/icons/hicolor/64x64/apps/{trimmed}.png"),
                format!("/usr/share/icons/hicolor/32x32/apps/{trimmed}.png"),
                format!("/usr/share/icons/hicolor/scalable/apps/{trimmed}.svg"),
                format!("/usr/share/pixmaps/{trimmed}.png"),
                format!("/usr/share/pixmaps/{trimmed}.svg"),
            ];
            search_paths.into_iter().map(PathBuf::from).find(|p| p.exists())
        }?;

        let bytes = fs::read(&candidate).ok()?;
        if bytes.is_empty() || bytes.len() > 256 * 1024 {
            return None;
        }
        let mime = match candidate.extension().and_then(|e| e.to_str()) {
            Some("svg") => "image/svg+xml",
            _ => "image/png",
        };
        Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
    }

    pub(crate) fn parse_desktop_file(content: &str) -> Option<InstalledApp> {
        let mut in_entry = false;
        let mut name: Option<String> = None;
        let mut wm_class: Option<String> = None;
        let mut exec: Option<String> = None;
        let mut icon: Option<String> = None;
        let mut no_display = false;
        let mut hidden = false;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_entry = trimmed == "[Desktop Entry]";
                continue;
            }
            if !in_entry || trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                match k.trim() {
                    "Name" if name.is_none() => name = Some(v.trim().to_string()),
                    "StartupWMClass" => wm_class = Some(v.trim().to_string()),
                    "Exec" if exec.is_none() => exec = Some(v.trim().to_string()),
                    "Icon" if icon.is_none() => icon = Some(v.trim().to_string()),
                    "NoDisplay" => no_display = v.trim().eq_ignore_ascii_case("true"),
                    "Hidden" => hidden = v.trim().eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }

        if no_display || hidden {
            return None;
        }
        let name = name?;
        let id = wm_class
            .filter(|s| !s.is_empty())
            .or_else(|| {
                exec.as_deref()
                    .and_then(|e| e.split_whitespace().next())
                    .and_then(|bin| Path::new(bin).file_name().and_then(|f| f.to_str()))
                    .map(String::from)
            })
            .unwrap_or_else(|| name.to_ascii_lowercase());

        let icon_data_url = icon.as_deref().and_then(resolve_linux_icon);
        let category = infer_app_category(&id, &name);
        Some(InstalledApp {
            id,
            name,
            icon_data_url,
            category,
        })
    }

    pub fn scan_linux_apps() -> Vec<InstalledApp> {
        let mut dirs_to_scan = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
        ];
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(home.join(".local/share/applications"));
        }

        let mut results = Vec::new();
        for dir in dirs_to_scan {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
                    if let Ok(raw) = fs::read_to_string(&path) {
                        if let Some(app) = parse_desktop_file(&raw) {
                            results.push(app);
                        }
                    }
                }
            }
        }
        results
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::{infer_app_category, InstalledApp};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn walk_shortcuts(dir: &Path, depth: usize, out: &mut Vec<InstalledApp>) {
        if depth == 0 || !dir.exists() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk_shortcuts(&path, depth - 1, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let lower = stem.to_ascii_lowercase();
                    if lower.contains("uninstall") || lower.contains("readme") {
                        continue;
                    }
                    let id = format!("{}.exe", lower.replace(' ', ""));
                    let category = infer_app_category(&id, stem);
                    out.push(InstalledApp {
                        id,
                        name: stem.to_string(),
                        icon_data_url: None,
                        category,
                    });
                }
            }
        }
    }

    pub fn scan_windows_apps() -> Vec<InstalledApp> {
        let mut results = Vec::new();
        if let Ok(pd) = std::env::var("ProgramData") {
            walk_shortcuts(
                &PathBuf::from(pd).join("Microsoft/Windows/Start Menu/Programs"),
                3,
                &mut results,
            );
        }
        if let Ok(ad) = std::env::var("APPDATA") {
            walk_shortcuts(
                &PathBuf::from(ad).join("Microsoft/Windows/Start Menu/Programs"),
                3,
                &mut results,
            );
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_common_apps_accurately() {
        assert_eq!(
            infer_app_category("net.whatsapp.WhatsApp", "WhatsApp").as_deref(),
            Some("messaging")
        );
        assert_eq!(
            infer_app_category("com.google.Chrome", "Google Chrome").as_deref(),
            Some("browsers")
        );
        assert_eq!(
            infer_app_category("com.mitchellh.ghostty", "Ghostty").as_deref(),
            Some("terminal")
        );
        assert_eq!(
            infer_app_category("com.openai.chat", "ChatGPT").as_deref(),
            Some("ai")
        );
    }

    #[test]
    fn base64_encodes_png_bytes_cleanly() {
        assert_eq!(base64_encode(b"Itzam"), "SXR6YW0=");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_discovers_installed_apps_with_png_icons_off_main_thread() {
        let handle = std::thread::spawn(discover_installed_apps);
        let apps = handle.join().expect("app discovery thread should not panic");
        assert!(
            !apps.is_empty(),
            "should find at least system macOS apps in /System/Applications"
        );
        let with_png = apps
            .iter()
            .filter(|a| {
                a.icon_data_url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("data:image/png;base64,iVBOR"))
            })
            .count();
        assert!(
            with_png > 0,
            "expected valid PNG icons extracted via AppKit (found {} apps, 0 PNGs)",
            apps.len()
        );
    }
}
