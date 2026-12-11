use crate::ai::downloader::{
    emit_progress, stream_to_part_file, DownloadManager, DownloadProgressEvent, StreamDownloadError,
};
use crate::ai::AiError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tokio::process::Command;
use uuid::Uuid;

pub const RUNTIME_DOWNLOAD_ID: &str = "llama-server";

const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=10";
const FALLBACK_RELEASE_TAG: &str = "b13171";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    pub assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitHubReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

pub fn default_runtime_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("itzam")
        .join("runtime")
}

pub fn llama_server_binary_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// Starts downloading and installing the official `llama.cpp` `llama-server` binary for the
/// current OS and CPU architecture into `<data_local_dir>/itzam/runtime/`.
/// Emits `itzam://download-progress` events with `id = "llama-server"`, `kind = "runtime"`,
/// and immediately returns `"llama-server"`.
pub async fn install_llama_server(
    app: AppHandle,
    downloads: DownloadManager,
) -> Result<String, AiError> {
    let Some(cancel_rx) = downloads.begin_download(RUNTIME_DOWNLOAD_ID).await else {
        log::info!("llama-server runtime installation is already in progress");
        return Ok(RUNTIME_DOWNLOAD_ID.to_string());
    };

    tauri::async_runtime::spawn(async move {
        let runtime_dir = default_runtime_dir();
        if let Err(e) = tokio::fs::create_dir_all(&runtime_dir).await {
            emit_runtime_error(&app, 0, 0, &format!("failed to create runtime directory: {e}"));
            downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
            return;
        }

        emit_progress(
            &app,
            DownloadProgressEvent {
                id: RUNTIME_DOWNLOAD_ID.into(),
                kind: "runtime".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0.0,
                status: "downloading".into(),
                error: None,
            },
        );

        let asset = resolve_target_asset(
            downloads.http_client(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
        .await;

        let Some(asset) = asset else {
            emit_runtime_error(
                &app,
                0,
                0,
                &format!(
                    "No prebuilt llama-server binary available for {}/{}",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ),
            );
            downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
            return;
        };

        log::info!(
            "Installing llama-server runtime asset '{}' into {:?}",
            asset.name,
            runtime_dir
        );

        let download_dir = runtime_dir.join(".download");
        let part_path = download_dir.join(format!("{}.part", asset.name));
        let archive_path = download_dir.join(&asset.name);

        let download_res = stream_to_part_file(
            downloads.http_client(),
            &asset.browser_download_url,
            &part_path,
            asset.size,
            RUNTIME_DOWNLOAD_ID,
            "runtime",
            &app,
            cancel_rx,
        )
        .await;

        let downloaded_bytes = match download_res {
            Ok(bytes) => bytes,
            Err(StreamDownloadError::Cancelled) => {
                log::info!("Cancelled llama-server runtime installation");
                downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
                return;
            }
            Err(StreamDownloadError::Failed(msg)) => {
                log::warn!("llama-server runtime download failed: {msg}");
                downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
                return;
            }
        };

        if archive_path.exists() {
            let _ = tokio::fs::remove_file(&archive_path).await;
        }
        if let Err(e) = tokio::fs::rename(&part_path, &archive_path).await {
            emit_runtime_error(
                &app,
                downloaded_bytes,
                downloaded_bytes,
                &format!("failed to prepare runtime archive: {e}"),
            );
            downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
            return;
        }

        let staging_dir = runtime_dir.join(format!(".extract-{}", Uuid::new_v4()));
        let extract_result = extract_and_install(&archive_path, &staging_dir, &runtime_dir).await;

        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        let _ = tokio::fs::remove_file(&archive_path).await;
        let _ = tokio::fs::remove_dir(&download_dir).await;

        match extract_result {
            Ok(installed_bin) => {
                log::info!("Installed llama-server at {:?}", installed_bin);
                emit_progress(
                    &app,
                    DownloadProgressEvent {
                        id: RUNTIME_DOWNLOAD_ID.into(),
                        kind: "runtime".into(),
                        downloaded_bytes,
                        total_bytes: downloaded_bytes,
                        percent: 100.0,
                        status: "completed".into(),
                        error: None,
                    },
                );
            }
            Err(err) => {
                log::error!("Failed to install llama-server: {err}");
                emit_runtime_error(&app, downloaded_bytes, downloaded_bytes, &err);
            }
        }

        downloads.finish_download(RUNTIME_DOWNLOAD_ID).await;
    });

    Ok(RUNTIME_DOWNLOAD_ID.to_string())
}

async fn resolve_target_asset(
    http: &reqwest::Client,
    target_os: &str,
    target_arch: &str,
) -> Option<GitHubReleaseAsset> {
    match fetch_recent_releases(http).await {
        Ok(releases) => {
            for release in releases {
                if let Some(asset) = select_release_asset(&release.assets, target_os, target_arch) {
                    return Some(asset);
                }
            }
            log::warn!(
                "Recent llama.cpp releases had no matching asset for {}/{}; trying fallback {}",
                target_os,
                target_arch,
                FALLBACK_RELEASE_TAG
            );
        }
        Err(err) => {
            log::warn!("GitHub releases query failed ({err}); using fallback asset");
        }
    }

    fallback_release_asset(target_os, target_arch)
}

async fn fetch_recent_releases(http: &reqwest::Client) -> Result<Vec<GitHubRelease>, String> {
    let resp = http
        .get(GITHUB_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }

    resp.json::<Vec<GitHubRelease>>()
        .await
        .map_err(|e| format!("invalid GitHub releases JSON: {e}"))
}

/// Selects the best matching official llama.cpp binary archive for a given OS and CPU architecture.
pub fn select_release_asset(
    assets: &[GitHubReleaseAsset],
    target_os: &str,
    target_arch: &str,
) -> Option<GitHubReleaseAsset> {
    let is_archive = |name: &str| {
        let lower = name.to_ascii_lowercase();
        (lower.ends_with(".tar.gz") || lower.ends_with(".tgz") || lower.ends_with(".zip"))
            && lower.contains("bin-")
            && !lower.contains("xcframework")
            && !lower.contains("cudart")
            && !lower.contains("debug")
    };

    let candidates: Vec<&GitHubReleaseAsset> =
        assets.iter().filter(|a| is_archive(&a.name)).collect();

    let patterns: &[&[&str]] = match (target_os, target_arch) {
        ("macos", "aarch64") => &[&["macos", "arm64"]],
        ("macos", "x86_64") => &[&["macos", "x64"]],
        ("windows", "x86_64") => &[
            &["win", "vulkan", "x64"],
            &["win", "cpu", "x64"],
            &["win", "avx2", "x64"],
            &["win", "x64"],
        ],
        ("windows", "aarch64") => &[&["win", "cpu", "arm64"], &["win", "arm64"]],
        ("linux", "x86_64") => &[
            &["ubuntu", "vulkan", "x64"],
            &["ubuntu", "x64"],
            &["linux", "vulkan", "x64"],
            &["linux", "x64"],
        ],
        ("linux", "aarch64") => &[&["ubuntu", "arm64"], &["linux", "arm64"]],
        _ => &[],
    };

    let excluded_backends = ["cuda", "rocm", "hip", "sycl", "opencl", "kompute", "musl"];

    for required_tokens in patterns {
        if let Some(found) = candidates.iter().find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            required_tokens.iter().all(|tok| lower.contains(tok))
                && !excluded_backends.iter().any(|bad| lower.contains(bad))
        }) {
            return Some((*found).clone());
        }
    }

    None
}

pub fn fallback_release_asset(target_os: &str, target_arch: &str) -> Option<GitHubReleaseAsset> {
    let suffix = match (target_os, target_arch) {
        ("macos", "aarch64") => "macos-arm64.tar.gz",
        ("macos", "x86_64") => "macos-x64.tar.gz",
        ("windows", "x86_64") => "win-vulkan-x64.zip",
        ("windows", "aarch64") => "win-cpu-arm64.zip",
        ("linux", "x86_64") => "ubuntu-vulkan-x64.tar.gz",
        ("linux", "aarch64") => "ubuntu-vulkan-arm64.tar.gz",
        _ => return None,
    };

    let name = format!("llama-{FALLBACK_RELEASE_TAG}-bin-{suffix}");
    let browser_download_url = format!(
        "https://github.com/ggml-org/llama.cpp/releases/download/{FALLBACK_RELEASE_TAG}/{name}"
    );
    Some(GitHubReleaseAsset {
        name,
        browser_download_url,
        size: 0,
    })
}

async fn extract_and_install(
    archive_path: &Path,
    staging_dir: &Path,
    runtime_dir: &Path,
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(staging_dir)
        .await
        .map_err(|e| format!("failed to create staging dir: {e}"))?;

    extract_archive(archive_path, staging_dir).await?;

    let bin_name = llama_server_binary_name();
    let extracted_bin = find_file_recursive(staging_dir, bin_name)
        .ok_or_else(|| format!("extracted archive did not contain '{bin_name}'"))?;

    let source_dir = extracted_bin
        .parent()
        .ok_or_else(|| "cannot resolve extracted binary parent directory".to_string())?;

    let dest_bin = runtime_dir.join(bin_name);
    copy_with_permissions(&extracted_bin, &dest_bin, true)?;

    // Copy sibling shared libraries (.dylib / .so / .dll / .metal) needed by llama-server.
    if let Ok(entries) = fs::read_dir(source_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path == extracted_bin || !path.is_file() {
                continue;
            }
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                if is_runtime_shared_lib(fname) {
                    let dest = runtime_dir.join(fname);
                    let _ = copy_with_permissions(&path, &dest, true);
                }
            }
        }
    }

    Ok(dest_bin)
}

async fn extract_archive(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let lower = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(archive_path)
            .arg("-C")
            .arg(dest_dir)
            .status()
            .await
            .map_err(|e| format!("failed to run tar: {e}"))?;
        if status.success() {
            return Ok(());
        }
        return Err(format!("tar extraction exited with status {status}"));
    }

    if lower.ends_with(".zip") {
        #[cfg(unix)]
        {
            if let Ok(status) = Command::new("unzip")
                .arg("-oq")
                .arg(archive_path)
                .arg("-d")
                .arg(dest_dir)
                .status()
                .await
            {
                if status.success() {
                    return Ok(());
                }
            }
            if let Ok(status) = Command::new("tar")
                .arg("-xf")
                .arg(archive_path)
                .arg("-C")
                .arg(dest_dir)
                .status()
                .await
            {
                if status.success() {
                    return Ok(());
                }
            }
            #[cfg(target_os = "macos")]
            {
                if let Ok(status) = Command::new("ditto")
                    .arg("-xk")
                    .arg(archive_path)
                    .arg(dest_dir)
                    .status()
                    .await
                {
                    if status.success() {
                        return Ok(());
                    }
                }
            }
            return Err("failed to extract .zip archive (unzip/tar unavailable or failed)".into());
        }

        #[cfg(windows)]
        {
            if let Ok(status) = Command::new("tar")
                .arg("-xf")
                .arg(archive_path)
                .arg("-C")
                .arg(dest_dir)
                .status()
                .await
            {
                if status.success() {
                    return Ok(());
                }
            }
            let ps_script = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                archive_path.display().to_string().replace('\'', "''"),
                dest_dir.display().to_string().replace('\'', "''"),
            );
            let status = Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps_script])
                .status()
                .await
                .map_err(|e| format!("failed to run PowerShell Expand-Archive: {e}"))?;
            if status.success() {
                return Ok(());
            }
            return Err(format!("zip extraction failed with status {status}"));
        }
    }

    Err(format!("unsupported runtime archive format: {lower}"))
}

fn find_file_recursive(dir: &Path, target_name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, target_name) {
                return Some(found);
            }
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == target_name)
        {
            return Some(path);
        }
    }
    None
}

pub fn is_runtime_shared_lib(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".dylib")
        || lower.ends_with(".dll")
        || lower.ends_with(".so")
        || lower.contains(".so.")
        || lower.ends_with(".metal")
}

fn copy_with_permissions(src: &Path, dst: &Path, executable: bool) -> Result<(), String> {
    let tmp = dst.with_extension("tmp");
    fs::copy(src, &tmp).map_err(|e| format!("failed to copy {:?} -> {:?}: {e}", src, tmp))?;

    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&tmp, perms)
            .map_err(|e| format!("failed to set +x permissions on {:?}: {e}", tmp))?;
    }
    #[cfg(not(unix))]
    let _ = executable;

    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    fs::rename(&tmp, dst).map_err(|e| format!("failed to install {:?}: {e}", dst))?;
    Ok(())
}

fn emit_runtime_error(app: &AppHandle, downloaded: u64, total: u64, msg: &str) {
    emit_progress(
        app,
        DownloadProgressEvent {
            id: RUNTIME_DOWNLOAD_ID.into(),
            kind: "runtime".into(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 0.0,
            status: "error".into(),
            error: Some(msg.to_string()),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_assets() -> Vec<GitHubReleaseAsset> {
        let names = [
            "llama-b5500-bin-macos-arm64.tar.gz",
            "llama-b5500-bin-macos-x64.tar.gz",
            "llama-b5500-bin-win-cuda-12.4-x64.zip",
            "llama-b5500-bin-win-vulkan-x64.zip",
            "llama-b5500-bin-win-cpu-x64.zip",
            "llama-b5500-bin-ubuntu-vulkan-x64.tar.gz",
            "llama-b5500-bin-ubuntu-x64.tar.gz",
            "llama-b5500-xcframework.zip",
        ];
        names
            .iter()
            .map(|n| GitHubReleaseAsset {
                name: (*n).into(),
                browser_download_url: format!("https://example.com/{n}"),
                size: 10_000_000,
            })
            .collect()
    }

    #[test]
    fn selects_platform_appropriate_assets() {
        let assets = sample_assets();

        assert_eq!(
            select_release_asset(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "llama-b5500-bin-macos-arm64.tar.gz"
        );
        assert_eq!(
            select_release_asset(&assets, "macos", "x86_64")
                .unwrap()
                .name,
            "llama-b5500-bin-macos-x64.tar.gz"
        );
        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "llama-b5500-bin-win-vulkan-x64.zip"
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "llama-b5500-bin-ubuntu-vulkan-x64.tar.gz"
        );
    }

    #[test]
    fn falls_back_to_cpu_when_vulkan_absent() {
        let assets = vec![
            GitHubReleaseAsset {
                name: "llama-b5500-bin-win-cpu-x64.zip".into(),
                browser_download_url: "https://example.com/win-cpu".into(),
                size: 1,
            },
            GitHubReleaseAsset {
                name: "llama-b5500-bin-ubuntu-x64.zip".into(),
                browser_download_url: "https://example.com/ubuntu".into(),
                size: 1,
            },
        ];

        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "llama-b5500-bin-win-cpu-x64.zip"
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "llama-b5500-bin-ubuntu-x64.zip"
        );
    }

    #[test]
    fn recognizes_runtime_shared_libraries() {
        assert!(is_runtime_shared_lib("libllama.dylib"));
        assert!(is_runtime_shared_lib("libggml-metal.dylib"));
        assert!(is_runtime_shared_lib("libllama.so"));
        assert!(is_runtime_shared_lib("libllama.so.0"));
        assert!(is_runtime_shared_lib("ggml-vulkan.dll"));
        assert!(is_runtime_shared_lib("ggml-metal.metal"));
        assert!(!is_runtime_shared_lib("README.md"));
        assert!(!is_runtime_shared_lib("llama-cli"));
    }
}
