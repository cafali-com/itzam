# Releasing Itzam

Itzam ships signed builds for **macOS** (Apple Silicon & Intel), **Windows** (NSIS), and **Linux / Omarchy** (AppImage, `.deb`, `.rpm`, and AUR `itzam-bin`), with built-in updates powered by `tauri-plugin-updater`.

## 1. One-Time GitHub Secrets Setup

Open **GitHub → `cafali-com/itzam` → Settings → Secrets and variables → Actions** and add:

### Tauri Updater Signing (Required for all platforms)
The Ed25519 minisign keypair was generated outside the repository at `~/.itzam-signing/itzam.key` (its public key is already embedded in `src-tauri/tauri.conf.json`).

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | Full contents of `~/.itzam-signing/itzam.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Key password (leave empty if generated without one) |

> Keep `~/.itzam-signing/itzam.key` backed up in your password manager (1Password/Bitwarden). Never commit it to git.

### macOS Signing & Notarization (Apple Developer)
Export your **Developer ID Application** certificate as a `.p12` from Keychain Access and base64-encode it:

```bash
base64 -i DeveloperIDApplication.p12 | pbcopy
```

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | Base64-encoded `.p12` certificate |
| `APPLE_CERTIFICATE_PASSWORD` | Password set when exporting `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | Your Apple Developer account email |
| `APPLE_PASSWORD` | App-Specific Password from `appleid.apple.com` |
| `APPLE_TEAM_ID` | 10-character Apple Developer Team ID |

## 2. Cutting a Release

1. Make sure `cafali-com/itzam` is **Public** so `tauri-plugin-updater` can fetch `latest.json` without authentication.
2. Bump the version in all three manifests:
   - `package.json` (`"version"`)
   - `src-tauri/Cargo.toml` (`version`)
   - `src-tauri/tauri.conf.json` (`"version"`)
3. Commit, tag, and push:
   ```bash
   git add package.json src-tauri/Cargo.toml src-tauri/tauri.conf.json
   git commit -m "chore: release v0.1.0"
   git tag v0.1.0
   git push origin main --tags
   ```
4. GitHub Actions (`.github/workflows/release.yml`) builds and signs all 4 targets, uploads `.sig` signatures + `latest.json`, and creates a **Draft Release** on GitHub.
5. Review the draft release notes on GitHub and click **Publish release**.

## 3. Omarchy package (`itzam`)

Omarchy's own repository, [omacom-io/omarchy-pkgs](https://github.com/omacom-io/omarchy-pkgs), builds Itzam from the release tag. The recipe lives there in `pkgbuilds/itzam/`. Once it is merged, their bot watches our GitHub releases and proposes each new version, so a normal release needs no extra step.

Open a pull request there only when the build steps, dependencies, or installed files change.

## 4. Optional: Arch AUR (`itzam-bin`)

The AUR package is not published yet. It needs an AUR account. After publishing the GitHub Release:

```bash
cd packaging/aur
# Bump pkgver in PKGBUILD to match the new tag, then regenerate checksums & .SRCINFO on Arch/Omarchy:
updpkgsums
makepkg --printsrcinfo > .SRCINFO
```

Copy `PKGBUILD` and `.SRCINFO` to your `ssh://aur@aur.archlinux.org/itzam-bin.git` checkout and push. Users on Omarchy who installed via AUR will automatically see the update notice inside Itzam along with `yay -Syu itzam-bin`.
