#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod linux_portal;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelectionBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionContext {
    pub text: String,
    pub is_editable: bool,
    pub bounds: Option<SelectionBounds>,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApplyOutcome {
    ReplacedDirect,
    ReplacedSilentPaste,
    CopiedReadOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessibilityStatus {
    pub granted: bool,
    pub platform: String,
    pub instructions: String,
}

pub trait PlatformBridge: Send + Sync {
    fn check_accessibility(&self) -> AccessibilityStatus;
    fn capture_selection(&self) -> Result<Option<SelectionContext>, String>;
    fn apply_text(&self, text: &str, is_editable: bool) -> Result<ApplyOutcome, String>;
    fn copy_to_clipboard(&self, text: &str) -> Result<(), String>;
}

pub fn create_platform_bridge() -> Box<dyn PlatformBridge> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsBridge::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsBridge::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxBridge::new())
    }
}
