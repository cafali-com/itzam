# Itzam

**Itzam** *(named after Itzamná, Maya deity of wisdom and writing)* is a fast, 100% open-source, local-first writing assistant for macOS, Windows, and Linux.

Select any text in any app to get an unobtrusive floating action menu — **Fix Grammar**, **Refine**, **Concise**, **Translate**, or custom **Ask Itzam…** edits — with inline word diffs, follow-up **Tweak result…** refinement, app-aware **Profiles**, and local GGUF inference via `llama-server`.

## Tech Stack
- **Shell & Native OS Integration**: Tauri v2 (Rust) — native macOS Accessibility/NSPanel, Omarchy/Arch Hyprland IPC, and Windows UIA/Win32
- **UI**: SolidJS + TypeScript + Pure CSS Design Tokens (zero Virtual DOM, split `overlay.html` & `settings.html` entrypoints)
- **Local AI**: Managed `llama-server` with configurable active duration (`10s` / `30s` / `1m` / `5m` / `Immediate` / `Always`), non-thinking prompt templates, KV prompt caching, plus Ollama / LM Studio / OpenAI-compatible support
- **Context Profiles & App Picker**: Searchable installed-app picker with native OS icons, 1-click categories, and scoped `App + Window Title` rules
- **Language Detection**: Pure-Rust `lingua-rs` (<1 ms) with bilingual auto-flip translation

## Development

```bash
bun install
bun run tauri dev
```

## License

Licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**.
See https://www.gnu.org/licenses/gpl-3.0.txt for the full license text.
