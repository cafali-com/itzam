use crate::settings::ModelSettings;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const GGUF_MAGIC: &[u8; 4] = b"GGUF";
const GGUF_MIN_VERSION: u32 = 1;
const GGUF_MAX_VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufHeader {
    pub version: u32,
    pub tensor_count: u64,
    pub metadata_kv_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelAvailability {
    NotDownloaded,
    ManagedLocal,
    LinkedExternal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub family: String,
    pub badge: Option<String>,
    pub description: String,
    pub size_label: String,
    pub size_bytes: u64,
    /// 1..=5 visual meter bars (Superwhisper-style)
    pub speed_rating: u8,
    pub quality_rating: u8,
    pub multilingual_label: String,
    pub filename: String,
    pub match_tokens: Vec<String>,
    pub download_url: String,
    pub availability: ModelAvailability,
    pub local_path: Option<String>,
    pub source_label: Option<String>,
}

/// Superseded by smaller QAT builds: listed only while a copy already exists on disk.
const LEGACY_MODEL_IDS: [&str; 2] = ["gemma4-e2b-q4_k_m", "gemma4-e4b-q4_k_m"];

pub fn default_models_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("itzam")
        .join("models")
}

pub fn resolved_models_dir(settings: &ModelSettings) -> PathBuf {
    settings
        .models_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_models_dir)
}

/// Standard read-only directories where other local AI apps store GGUF files.
pub fn standard_shared_scan_dirs() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(home) = dirs::home_dir() {
        out.push(("LM Studio".into(), home.join(".lmstudio/models")));
        out.push(("LM Studio".into(), home.join(".cache/lm-studio/models")));
        out.push(("llama.cpp".into(), home.join(".cache/llama.cpp")));
        out.push(("Hugging Face".into(), home.join(".cache/huggingface/hub")));
        out.push(("Superwhisper".into(), home.join("Documents/superwhisper/models")));
    }
    if let Some(cache) = dirs::cache_dir() {
        out.push(("llama.cpp".into(), cache.join("llama.cpp")));
    }
    out
}

/// Fast <1ms check verifying the file begins with the GGUF magic bytes ("GGUF").
pub fn is_valid_gguf_file(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 4];
    f.read_exact(&mut header).is_ok() && &header == GGUF_MAGIC
}

/// Validates a GGUF file header (magic bytes, supported format version 1..=3, and header counts).
pub fn validate_gguf_header(path: &Path) -> Result<GgufHeader, String> {
    let mut file = File::open(path).map_err(|e| format!("failed to open GGUF file: {e}"))?;
    let mut prefix = [0u8; 8];
    file.read_exact(&mut prefix)
        .map_err(|e| format!("file too small to be a valid GGUF header: {e}"))?;

    if &prefix[0..4] != GGUF_MAGIC {
        return Err("invalid GGUF magic header (expected 'GGUF')".into());
    }

    let version = u32::from_le_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]);
    if !(GGUF_MIN_VERSION..=GGUF_MAX_VERSION).contains(&version) {
        return Err(format!("unsupported GGUF version: {version}"));
    }

    let (tensor_count, metadata_kv_count) = if version == 1 {
        let mut counts = [0u8; 8];
        file.read_exact(&mut counts)
            .map_err(|e| format!("truncated GGUF v1 header: {e}"))?;
        (
            u32::from_le_bytes([counts[0], counts[1], counts[2], counts[3]]) as u64,
            u32::from_le_bytes([counts[4], counts[5], counts[6], counts[7]]) as u64,
        )
    } else {
        let mut counts = [0u8; 16];
        file.read_exact(&mut counts)
            .map_err(|e| format!("truncated GGUF v{version} header: {e}"))?;
        (
            u64::from_le_bytes(counts[0..8].try_into().expect("8 bytes")),
            u64::from_le_bytes(counts[8..16].try_into().expect("8 bytes")),
        )
    };

    Ok(GgufHeader {
        version,
        tensor_count,
        metadata_kv_count,
    })
}

fn collect_gguf_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !dir.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_gguf_files(&path, depth - 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
            && is_valid_gguf_file(&path)
        {
            out.push(path);
        }
    }
}

pub fn curated_catalog(settings: &ModelSettings) -> Vec<CatalogModel> {
    let mut models = vec![
        CatalogModel {
            id: "qwen3.5-0.8b-q4_k_m".into(),
            name: "Qwen 3.5 0.8B".into(),
            family: "Qwen".into(),
            badge: Some("ULTRA-LIGHT".into()),
            description: "Fastest local model (~530 MB). Runs on almost any CPU-only computer. Best for quick, simple fixes.".into(),
            size_label: "530 MB".into(),
            size_bytes: 532_517_120,
            speed_rating: 5,
            quality_rating: 2,
            multilingual_label: "200+ langs".into(),
            filename: "Qwen3.5-0.8B-Q4_K_M.gguf".into(),
            match_tokens: vec!["qwen3.5".into(), "0.8b".into()],
            download_url: "https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/main/Qwen3.5-0.8B-Q4_K_M.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "qwen3.5-2b-q4_k_m".into(),
            name: "Qwen 3.5 2B".into(),
            family: "Qwen".into(),
            badge: Some("LIGHT".into()),
            description: "Light and fast for computers with limited memory. Handles basic grammar and short rewrites in 200+ languages.".into(),
            size_label: "1.3 GB".into(),
            size_bytes: 1_280_835_840,
            speed_rating: 5,
            quality_rating: 3,
            multilingual_label: "200+ langs".into(),
            filename: "Qwen3.5-2B-Q4_K_M.gguf".into(),
            match_tokens: vec!["qwen3.5".into(), "2b".into()],
            download_url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/main/Qwen3.5-2B-Q4_K_M.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "gemma4-e2b-qat-q4_k_xl".into(),
            name: "Gemma 4 E2B QAT".into(),
            family: "Gemma".into(),
            badge: Some("DEFAULT".into()),
            description: "Best all-around default for 8 GB+ computers. Strong grammar, natural rewrites, and translation at ~2.6 GB.".into(),
            size_label: "2.6 GB".into(),
            size_bytes: 2_620_370_976,
            speed_rating: 4,
            quality_rating: 4,
            multilingual_label: "140+ langs".into(),
            filename: "gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf".into(),
            match_tokens: vec!["gemma-4".into(), "e2b".into(), "qat".into()],
            download_url: "https://huggingface.co/unsloth/gemma-4-E2B-it-qat-GGUF/resolve/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "gemma4-e2b-q4_k_m".into(),
            name: "Gemma 4 E2B".into(),
            family: "Gemma".into(),
            badge: None,
            description: "Natural, human-sounding English & European prose in a compact ~3.1 GB edge footprint.".into(),
            size_label: "3.1 GB".into(),
            size_bytes: 3_106_738_272,
            speed_rating: 4,
            quality_rating: 4,
            multilingual_label: "140+ langs".into(),
            filename: "gemma-4-E2B-it-Q4_K_M.gguf".into(),
            match_tokens: vec!["gemma-4".into(), "e2b".into()],
            download_url: "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/main/gemma-4-E2B-it-Q4_K_M.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "qwen3.5-4b-q4_k_m".into(),
            name: "Qwen 3.5 4B".into(),
            family: "Qwen".into(),
            badge: None,
            description: "Larger Qwen for 16 GB+ Apple Silicon or GPU machines. Solid rewrites in 200+ languages.".into(),
            size_label: "2.7 GB".into(),
            size_bytes: 2_740_937_888,
            speed_rating: 3,
            quality_rating: 4,
            multilingual_label: "200+ langs".into(),
            filename: "Qwen3.5-4B-Q4_K_M.gguf".into(),
            match_tokens: vec!["qwen3.5".into(), "4b".into()],
            download_url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "gemma4-e4b-qat-q4_k_xl".into(),
            name: "Gemma 4 E4B QAT".into(),
            family: "Gemma".into(),
            badge: Some("BEST QUALITY".into()),
            description: "Most accurate grammar and polished rewrites. Needs 16 GB+ Apple Silicon or a discrete GPU.".into(),
            size_label: "4.2 GB".into(),
            size_bytes: 4_215_695_776,
            speed_rating: 3,
            quality_rating: 5,
            multilingual_label: "140+ langs".into(),
            filename: "gemma-4-E4B-it-qat-UD-Q4_K_XL.gguf".into(),
            match_tokens: vec!["gemma-4".into(), "e4b".into(), "qat".into()],
            download_url: "https://huggingface.co/unsloth/gemma-4-E4B-it-qat-GGUF/resolve/main/gemma-4-E4B-it-qat-UD-Q4_K_XL.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
        CatalogModel {
            id: "gemma4-e4b-q4_k_m".into(),
            name: "Gemma 4 E4B".into(),
            family: "Gemma".into(),
            badge: None,
            description: "High-polish prose and idiomatic rewrites for 16 GB+ Apple Silicon or discrete GPU systems.".into(),
            size_label: "5.0 GB".into(),
            size_bytes: 4_977_171_584,
            speed_rating: 3,
            quality_rating: 5,
            multilingual_label: "140+ langs".into(),
            filename: "gemma-4-E4B-it-Q4_K_M.gguf".into(),
            match_tokens: vec!["gemma-4".into(), "e4b".into()],
            download_url: "https://huggingface.co/unsloth/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf".into(),
            availability: ModelAvailability::NotDownloaded,
            local_path: None,
            source_label: None,
        },
    ];

    // 1. Check Itzam-managed folder first
    let managed_dir = resolved_models_dir(settings);
    let mut managed_files = Vec::new();
    collect_gguf_files(&managed_dir, 3, &mut managed_files);

    // 2. Optionally scan external shared GGUF folders read-only
    let mut external_files: Vec<(String, PathBuf)> = Vec::new();
    if settings.scan_shared_folders {
        for (source, dir) in standard_shared_scan_dirs() {
            let mut found = Vec::new();
            collect_gguf_files(&dir, 4, &mut found);
            for path in found {
                external_files.push((source.clone(), path));
            }
        }
        for custom in &settings.extra_scan_folders {
            let mut found = Vec::new();
            collect_gguf_files(Path::new(custom), 4, &mut found);
            for path in found {
                external_files.push(("Custom Folder".into(), path));
            }
        }
    }

    for model in &mut models {
        let exact = managed_dir.join(&model.filename);
        if exact.exists() && is_valid_gguf_file(&exact) {
            model.availability = ModelAvailability::ManagedLocal;
            model.local_path = Some(exact.to_string_lossy().into_owned());
            model.source_label = Some("Itzam".into());
            continue;
        }

        if let Some(found) = managed_files.iter().find(|p| matches_model(p, &model.match_tokens)) {
            model.availability = ModelAvailability::ManagedLocal;
            model.local_path = Some(found.to_string_lossy().into_owned());
            model.source_label = Some("Itzam".into());
            continue;
        }

        if let Some((source, found)) = external_files
            .iter()
            .find(|(_, p)| matches_model(p, &model.match_tokens))
        {
            model.availability = ModelAvailability::LinkedExternal;
            model.local_path = Some(found.to_string_lossy().into_owned());
            model.source_label = Some(source.clone());
        }
    }

    models.retain(|m| {
        m.availability != ModelAvailability::NotDownloaded
            || !LEGACY_MODEL_IDS.contains(&m.id.as_str())
    });
    models
}

fn matches_model(path: &Path, tokens: &[String]) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // QAT builds share the base model's name tokens, so only match them to QAT entries.
    let wants_qat = tokens.iter().any(|tok| tok == "qat");
    name.contains("qat") == wants_qat && tokens.iter().all(|tok| name.contains(tok))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use uuid::Uuid;

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("itzam-gguf-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let mut f = File::create(&path).unwrap();
        f.write_all(bytes).unwrap();
        path
    }

    #[test]
    fn validates_valid_gguf_v3_header() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&42u64.to_le_bytes());
        bytes.extend_from_slice(&17u64.to_le_bytes());

        let path = temp_file("model.gguf", &bytes);
        assert!(is_valid_gguf_file(&path));
        let hdr = validate_gguf_header(&path).expect("valid v3 header");
        assert_eq!(
            hdr,
            GgufHeader {
                version: 3,
                tensor_count: 42,
                metadata_kv_count: 17,
            }
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn validates_valid_gguf_v1_header() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&10u32.to_le_bytes());
        bytes.extend_from_slice(&5u32.to_le_bytes());

        let path = temp_file("legacy.gguf", &bytes);
        assert!(is_valid_gguf_file(&path));
        let hdr = validate_gguf_header(&path).expect("valid v1 header");
        assert_eq!(hdr.version, 1);
        assert_eq!(hdr.tensor_count, 10);
        assert_eq!(hdr.metadata_kv_count, 5);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rejects_invalid_magic_and_html_pages() {
        let path = temp_file("error.gguf", b"<!DOCTYPE html><html>404 Not Found</html>");
        assert!(!is_valid_gguf_file(&path));
        assert!(validate_gguf_header(&path).is_err());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rejects_truncated_and_unsupported_version_gguf() {
        let truncated = temp_file("short.gguf", b"GGUF\x03\x00\x00\x00");
        assert!(is_valid_gguf_file(&truncated));
        assert!(validate_gguf_header(&truncated).is_err());
        let _ = fs::remove_dir_all(truncated.parent().unwrap());

        let mut bad_ver = Vec::new();
        bad_ver.extend_from_slice(b"GGUF");
        bad_ver.extend_from_slice(&99u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u64.to_le_bytes());
        bad_ver.extend_from_slice(&0u64.to_le_bytes());
        let bad_path = temp_file("badver.gguf", &bad_ver);
        assert!(validate_gguf_header(&bad_path).is_err());
        let _ = fs::remove_dir_all(bad_path.parent().unwrap());
    }

    fn catalog_with_files(files: &[&str]) -> Vec<CatalogModel> {
        let dir = std::env::temp_dir().join(format!("itzam-catalog-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for name in files {
            fs::write(dir.join(name), b"GGUF\x03\x00\x00\x00").unwrap();
        }
        let mut settings = crate::settings::Settings::default().models;
        settings.models_dir = Some(dir.to_string_lossy().into_owned());
        settings.scan_shared_folders = false;
        let models = curated_catalog(&settings);
        let _ = fs::remove_dir_all(dir);
        models
    }

    fn local_ids(models: &[CatalogModel]) -> Vec<&str> {
        models
            .iter()
            .filter(|m| m.local_path.is_some())
            .map(|m| m.id.as_str())
            .collect()
    }

    #[test]
    fn hides_legacy_gemma_until_a_copy_exists() {
        let fresh = catalog_with_files(&[]);
        assert!(fresh.iter().all(|m| !LEGACY_MODEL_IDS.contains(&m.id.as_str())));
        assert!(fresh.iter().any(|m| m.id == "gemma4-e2b-qat-q4_k_xl"));

        let existing = catalog_with_files(&["gemma-4-E2B-it-Q4_K_M.gguf"]);
        assert_eq!(local_ids(&existing), vec!["gemma4-e2b-q4_k_m"]);
    }

    #[test]
    fn qat_file_does_not_match_regular_entry() {
        // Renamed copies exercise token matching rather than the exact filename path.
        let models = catalog_with_files(&["my-gemma-4-e4b-qat.gguf"]);
        assert_eq!(local_ids(&models), vec!["gemma4-e4b-qat-q4_k_xl"]);
    }
}
