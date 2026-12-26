//! Opens official Itzam website pages in the default browser.
//!
//! The frontend sends a page name, never a URL, so this can only open the
//! destinations listed here.

use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebsitePage {
    Home,
    Privacy,
    Terms,
    OpenSource,
}

impl WebsitePage {
    pub fn url(self) -> &'static str {
        match self {
            Self::Home => "https://itzam.cafali.com/",
            Self::Privacy => "https://itzam.cafali.com/privacy",
            Self::Terms => "https://itzam.cafali.com/terms",
            Self::OpenSource => "https://itzam.cafali.com/open-source",
        }
    }
}

fn browser_command(url: &str) -> Command {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut cmd = Command::new("rundll32");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = Command::new("xdg-open");

    cmd.arg(url);
    cmd
}

pub fn open(page: WebsitePage) -> Result<(), String> {
    let mut child = browser_command(page.url())
        .spawn()
        .map_err(|e| format!("Failed to open browser: {e}"))?;
    // Some openers stay alive as long as the browser does, so wait off-thread.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(name: &str) -> Result<WebsitePage, serde_json::Error> {
        serde_json::from_value(serde_json::Value::String(name.into()))
    }

    #[test]
    fn page_names_map_to_official_urls() {
        for (name, url) in [
            ("home", "https://itzam.cafali.com/"),
            ("privacy", "https://itzam.cafali.com/privacy"),
            ("terms", "https://itzam.cafali.com/terms"),
            ("open_source", "https://itzam.cafali.com/open-source"),
        ] {
            assert_eq!(parse(name).unwrap().url(), url);
        }
    }

    #[test]
    fn rejects_urls_and_unknown_pages() {
        for name in ["https://example.com", "https://itzam.cafali.com/", "file:///etc", "", "Home"] {
            assert!(parse(name).is_err(), "{name:?} should be rejected");
        }
    }

    #[test]
    fn opener_receives_the_url_as_its_last_argument() {
        let cmd = browser_command(WebsitePage::Privacy.url());
        assert_eq!(
            cmd.get_args().last().unwrap(),
            "https://itzam.cafali.com/privacy"
        );
    }
}
