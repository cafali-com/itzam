use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdaterEnvironment {
    pub current_version: String,
    pub platform: String,
    pub package_managed: bool,
    pub package_manager: Option<String>,
    pub update_command: Option<String>,
    pub can_self_update: bool,
    pub just_updated_from: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub date: Option<String>,
    pub notes: Option<String>,
    pub env: UpdaterEnvironment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: f32,
    pub version: Option<String>,
    pub error: Option<String>,
}

/// Pure helper for classifying how Linux Itzam was installed (testable on every OS).
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn classify_linux_install(
    is_appimage: bool,
    is_flatpak: bool,
    pacman_package: Option<&str>,
    owned_by_dpkg: bool,
    owned_by_rpm: bool,
    has_yay: bool,
    has_paru: bool,
    is_omarchy: bool,
) -> (bool, Option<String>, Option<String>) {
    if is_appimage {
        return (false, None, None);
    }
    if is_flatpak {
        return (
            true,
            Some("Flatpak".into()),
            Some("flatpak update org.itzam.app".into()),
        );
    }
    if let Some(package) = pacman_package {
        // `-bin` and `-git` packages come from the AUR; plain `itzam` comes from a pacman repo.
        let from_aur = package.ends_with("-bin") || package.ends_with("-git");
        let aur_helper = if has_yay {
            Some("yay")
        } else if has_paru {
            Some("paru")
        } else {
            None
        };
        return match aur_helper {
            Some(helper) if from_aur => (
                true,
                Some("pacman / AUR".into()),
                Some(format!("{helper} -Syu {package}")),
            ),
            _ if is_omarchy && !from_aur => (
                true,
                Some("Omarchy".into()),
                Some("omarchy update".into()),
            ),
            _ => (
                true,
                Some("pacman".into()),
                Some("sudo pacman -Syu".into()),
            ),
        };
    }
    if owned_by_dpkg {
        return (
            true,
            Some("dpkg / apt".into()),
            Some("sudo apt update && sudo apt upgrade itzam".into()),
        );
    }
    if owned_by_rpm {
        return (
            true,
            Some("rpm / dnf".into()),
            Some("sudo dnf upgrade itzam".into()),
        );
    }
    (false, None, None)
}

#[cfg(target_os = "linux")]
fn command_succeeds(bin: &str, args: &[&str]) -> bool {
    std::process::Command::new(bin)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Name of the pacman package that owns `path`, if any.
#[cfg(target_os = "linux")]
fn pacman_owner(path: &str) -> Option<String> {
    let output = std::process::Command::new("pacman")
        .args(["-Qoq", path])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(target_os = "linux")]
fn binary_exists(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}

/// Detect the current platform and whether Itzam is managed by an OS package manager (such as
/// pacman/AUR on Omarchy/Arch Linux), where in-app binary replacement should defer to the package manager.
pub fn detect_updater_environment() -> UpdaterEnvironment {
    let current_version = env!("CARGO_PKG_VERSION").to_string();

    #[cfg(target_os = "macos")]
    {
        UpdaterEnvironment {
            current_version,
            platform: "macos".into(),
            package_managed: false,
            package_manager: None,
            update_command: None,
            can_self_update: true,
            just_updated_from: None,
        }
    }

    #[cfg(target_os = "windows")]
    {
        UpdaterEnvironment {
            current_version,
            platform: "windows".into(),
            package_managed: false,
            package_manager: None,
            update_command: None,
            can_self_update: true,
            just_updated_from: None,
        }
    }

    #[cfg(target_os = "linux")]
    {
        let is_appimage = std::env::var_os("APPIMAGE").is_some();
        let is_flatpak = std::env::var_os("FLATPAK_ID").is_some();
        let exe_str = std::env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(String::from));

        let (pacman_package, owned_by_dpkg, owned_by_rpm) = if !is_appimage && !is_flatpak {
            if let Some(ref exe) = exe_str {
                let pac = pacman_owner(exe);
                let deb = pac.is_none() && binary_exists("dpkg") && command_succeeds("dpkg", &["-S", exe]);
                let rpm =
                    pac.is_none() && !deb && binary_exists("rpm") && command_succeeds("rpm", &["-qf", exe]);
                (pac, deb, rpm)
            } else {
                (None, false, false)
            }
        } else {
            (None, false, false)
        };

        let has_yay = binary_exists("yay");
        let has_paru = binary_exists("paru");
        let (package_managed, package_manager, update_command) = classify_linux_install(
            is_appimage,
            is_flatpak,
            pacman_package.as_deref(),
            owned_by_dpkg,
            owned_by_rpm,
            has_yay,
            has_paru,
            binary_exists("omarchy-update"),
        );

        UpdaterEnvironment {
            current_version,
            platform: "linux".into(),
            package_managed,
            package_manager,
            update_command,
            can_self_update: !package_managed,
            just_updated_from: None,
        }
    }
}

fn friendly_updater_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("404") || lower.contains("not found") || lower.contains("could not fetch a valid release json") {
        return "No published release manifest was found yet (releases appear once v0.1.0+ is published publicly on GitHub).".into();
    }
    if lower.contains("dns") || lower.contains("connection") || lower.contains("timed out") {
        return format!("Could not reach GitHub Releases ({raw}). Check your internet connection.");
    }
    raw.to_string()
}

pub async fn check_for_updates(app: &AppHandle) -> Result<UpdateCheckResult, String> {
    let env = detect_updater_environment();
    let updater = app
        .updater()
        .map_err(|e| format!("Updater unavailable: {e}"))?;

    match updater.check().await {
        Ok(Some(update)) => {
            let result = UpdateCheckResult {
                available: true,
                current_version: env.current_version.clone(),
                version: Some(update.version.clone()),
                date: update.date.map(|d| d.to_string()),
                notes: update.body.clone(),
                env,
            };
            let _ = app.emit("itzam://update-available", &result);
            Ok(result)
        }
        Ok(None) => Ok(UpdateCheckResult {
            available: false,
            current_version: env.current_version.clone(),
            version: None,
            date: None,
            notes: None,
            env,
        }),
        Err(err) => Err(friendly_updater_error(&err.to_string())),
    }
}

pub async fn install_update(app: &AppHandle) -> Result<(), String> {
    let env = detect_updater_environment();
    if env.package_managed {
        let cmd = env
            .update_command
            .as_deref()
            .unwrap_or("your system package manager");
        return Err(format!(
            "This copy of Itzam is managed by {}. Update it with: {}",
            env.package_manager.as_deref().unwrap_or("your package manager"),
            cmd
        ));
    }

    let updater = app
        .updater()
        .map_err(|e| format!("Updater unavailable: {e}"))?;

    let Some(update) = updater
        .check()
        .await
        .map_err(|e| friendly_updater_error(&e.to_string()))?
    else {
        let _ = app.emit(
            "itzam://update-progress",
            UpdateProgressEvent {
                stage: "up_to_date".into(),
                downloaded_bytes: 0,
                total_bytes: None,
                percent: 100.0,
                version: None,
                error: None,
            },
        );
        return Ok(());
    };

    let target_version = update.version.clone();
    let downloaded = Arc::new(AtomicU64::new(0));
    let downloaded_for_cb = downloaded.clone();
    let app_for_chunk = app.clone();
    let version_for_chunk = target_version.clone();

    let app_for_finish = app.clone();
    let version_for_finish = target_version.clone();

    update
        .download_and_install(
            move |chunk_len, content_len| {
                let total_so_far =
                    downloaded_for_cb.fetch_add(chunk_len as u64, Ordering::Relaxed) + chunk_len as u64;
                let percent = content_len
                    .filter(|&tot| tot > 0)
                    .map(|tot| ((total_so_far as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as f32)
                    .unwrap_or(0.0);
                let _ = app_for_chunk.emit(
                    "itzam://update-progress",
                    UpdateProgressEvent {
                        stage: "downloading".into(),
                        downloaded_bytes: total_so_far,
                        total_bytes: content_len,
                        percent,
                        version: Some(version_for_chunk.clone()),
                        error: None,
                    },
                );
            },
            move || {
                let _ = app_for_finish.emit(
                    "itzam://update-progress",
                    UpdateProgressEvent {
                        stage: "installing".into(),
                        downloaded_bytes: 0,
                        total_bytes: None,
                        percent: 100.0,
                        version: Some(version_for_finish.clone()),
                        error: None,
                    },
                );
            },
        )
        .await
        .map_err(|e| {
            let msg = friendly_updater_error(&e.to_string());
            let _ = app.emit(
                "itzam://update-progress",
                UpdateProgressEvent {
                    stage: "error".into(),
                    downloaded_bytes: 0,
                    total_bytes: None,
                    percent: 0.0,
                    version: Some(target_version.clone()),
                    error: Some(msg.clone()),
                },
            );
            msg
        })?;

    let _ = app.emit(
        "itzam://update-progress",
        UpdateProgressEvent {
            stage: "relaunching".into(),
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 100.0,
            version: Some(target_version),
            error: None,
        },
    );

    // Relaunch cleanly into the newly installed version
    // Drop the socket first, or the new process could defer to this one as it exits.
    #[cfg(target_os = "linux")]
    let _ = std::fs::remove_file(crate::platform::linux::trigger_socket_path());

    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_linux_package_managers_and_appimage() {
        let managed = |manager: &str, cmd: &str| (true, Some(manager.into()), Some(cmd.into()));
        let pacman = |package, yay, paru, omarchy| {
            classify_linux_install(false, false, Some(package), false, false, yay, paru, omarchy)
        };

        // AppImage can always self-update even on Arch/Omarchy
        assert_eq!(
            classify_linux_install(true, false, Some("itzam"), false, false, true, false, true),
            (false, None, None)
        );
        // Omarchy repo package, even though Omarchy also ships yay
        assert_eq!(pacman("itzam", true, false, true), managed("Omarchy", "omarchy update"));
        // Repo or locally built package on plain Arch
        assert_eq!(pacman("itzam", true, true, false), managed("pacman", "sudo pacman -Syu"));
        // AUR packages use the installed helper and the real package name
        assert_eq!(
            pacman("itzam-bin", true, true, true),
            managed("pacman / AUR", "yay -Syu itzam-bin")
        );
        assert_eq!(
            pacman("itzam-git", false, true, false),
            managed("pacman / AUR", "paru -Syu itzam-git")
        );
        // Debian/Ubuntu .deb
        assert_eq!(
            classify_linux_install(false, false, None, true, false, false, false, false),
            managed("dpkg / apt", "sudo apt update && sudo apt upgrade itzam")
        );
        // Unmanaged dev / standalone binary
        assert_eq!(
            classify_linux_install(false, false, None, false, false, false, false, false),
            (false, None, None)
        );
    }

    #[test]
    fn friendly_error_explains_missing_release_manifest() {
        let msg = friendly_updater_error("Could not fetch a valid release JSON from the remote");
        assert!(msg.contains("No published release manifest"));
    }

    #[test]
    fn detects_current_platform_environment() {
        let env = detect_updater_environment();
        assert!(!env.current_version.is_empty());
        assert!(matches!(
            env.platform.as_str(),
            "macos" | "windows" | "linux"
        ));
    }
}
