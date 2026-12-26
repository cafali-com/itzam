<p align="center">
  <img src="assets/readme-hero.png" alt="Itzam fixing the grammar of a selected message, with each change highlighted" width="100%">
</p>

<h3 align="center">The fast, private, open-source Grammarly alternative.</h3>

<p align="center">
  Fix grammar, polish, shorten, and translate text in the apps you already use.<br>
  The AI runs on your computer, so your words stay there and short edits can finish in under a second.
</p>

<p align="center">
  <a href="https://github.com/cafali-com/itzam/releases/latest"><img src="https://img.shields.io/github/v/release/cafali-com/itzam?label=download&color=2e6f40" alt="Download the latest release"></a>
  <img src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-2e6f40" alt="macOS, Windows, and Linux">
  <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-2e6f40" alt="GPL-3.0-or-later license">
</p>

<p align="center">
  <a href="https://itzam.cafali.com/"><b>Official website</b></a> ·
  <a href="https://github.com/cafali-com/itzam/releases/latest"><b>Download Itzam</b></a> ·
  <a href="#get-started">Get started</a> ·
  <a href="#fast">Speed</a> ·
  <a href="#private">Privacy</a> ·
  <a href="#pick-your-model">Models</a>
</p>

<p align="center">
  <a href="https://itzam.cafali.com/privacy">Privacy Policy</a> ·
  <a href="https://itzam.cafali.com/terms">Terms of Use</a> ·
  <a href="https://itzam.cafali.com/open-source">Open Source</a>
</p>

## Why Itzam

I wanted to replace Grammarly, and now Superhuman Go, for the things I used every day: correcting a message, cleaning up an email, and translating a reply. Both depend on someone else's servers: Grammarly [needs an internet connection](https://support.grammarly.com/hc/en-us/articles/115000091011-Can-I-use-Grammarly-offline), and Superhuman Go [runs in the cloud](https://support.grammarly.com/hc/en-us/articles/47423900529933-Superhuman-Go-app-guide).

A small AI model on your laptop can do those jobs now. Itzam puts one a shortcut away in your chat, email, browser, or editor.

## How it works

1. **Select text** in any app and click the small Itzam button, or press <kbd>⌘</kbd> <kbd>Shift</kbd> <kbd>G</kbd> (<kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>G</kbd> on Windows, <kbd>Super</kbd> <kbd>Shift</kbd> <kbd>R</kbd> on Linux).
2. **Pick an action.** Itzam shows you each word it changed.
3. **Press Enter** to replace your text, or type a follow-up like "make it friendlier".

## Fast

- **About 0.4 seconds per edit.** That is what the three examples below took on an M5 Max with the model loaded. Older computers will take longer.
- **No upload, no queue.** Your text goes straight to the model on your machine, so a slow connection can't hold you up.
- **A head start.** Itzam begins loading the model when you open the menu, before you pick an action.
- **Built for the keyboard.** Open the menu with a shortcut, press <kbd>1</kbd> to fix grammar, and press <kbd>Enter</kbd> to accept.
- **Your choice of model.** Pick a smaller one for more speed or a larger one for better corrections.

## Private

- With the built-in engine, the model reads your text on your machine. After setup, you can turn off Wi-Fi and keep writing.
- There is no account, analytics, or telemetry.
- Itzam goes online to download the engine and models you choose, and to check GitHub for updates. You can turn off the automatic update check.
- Your recent rewrites are saved on your computer for 30 days so you can find them again. You can shorten that or turn history off.
- You can connect an OpenAI-compatible API if you want one. Itzam then sends your selected text to that provider. This is off by default.

Itzam is GPL-licensed, so you can read the code and check these claims yourself.

## See it in action

These are real results from the default model, Gemma 4 E2B QAT.

**Fix Grammar**
> hey, me and Sarah has finish the new onboarding flow, their is one bug left but it dont affect the launch. can you took a look before friday?

> ✅ Hey, Sarah and I finished the new onboarding flow. There's one bug left, but it doesn't affect the launch. Can you take a look before Friday?

**Concise**
> I just wanted to reach out and check in to see if you might have had a chance to take a look at the contract that I sent over to you last week, because we would really like to get it signed before the end of the month if at all possible.

> ✅ Have you had a chance to review the contract I sent last week? We aim to have it signed before the end of the month if possible.

**Translate**
> Thanks for the quick reply! The demo went great and the client wants to move forward. Can we set up a call on Thursday to go over the next steps?

> ✅ ¡Gracias por la rápida respuesta! La demostración fue excelente y el cliente quiere seguir adelante. ¿Podemos programar una llamada para el jueves para revisar los próximos pasos?

## What you get

- **Four actions, plus your own.** Fix Grammar, Refine, Concise, and Translate come built in. Save custom prompts as new actions, or type a one-off request into **Ask Itzam…**
- **Translation that knows your two languages.** Write in Spanish and get English, write in English and get Spanish. Choose any pair, or pin more languages to the menu.
- **The right tone for each app.** Profiles keep Slack casual and email polished, and tell the model to leave your code alone. You can create your own per app or window title.
- **Light on memory.** The model unloads after a minute of inactivity. You can change that, or keep it loaded.
- **An interface in 13 languages**, with dark and light themes.

## Itzam or Grammarly?

| | Itzam | Grammarly |
|---|---|---|
| Where your text is processed | Your computer | Its servers |
| Works offline | Yes, after setup | [No](https://support.grammarly.com/hc/en-us/articles/115000091011-Can-I-use-Grammarly-offline) |
| Price | Free | Free and paid plans |
| Source code | Open | Closed |
| Underlines mistakes as you type | No, you select text first | Yes |

## Get started

1. **[Download the latest release](https://github.com/cafali-com/itzam/releases/latest)** for your system, or use the [download page](https://itzam.cafali.com/#download) on the website:

   | System | File |
   |---|---|
   | macOS, Apple Silicon | `aarch64.dmg` |
   | macOS, Intel | `x64.dmg` |
   | Windows | `x64-setup.exe` or `.msi` |
   | Linux | `.AppImage`, `.deb`, or `.rpm` |

2. **Open Itzam.** The welcome screen installs the AI engine and suggests a model for your computer. On macOS, it also asks for Accessibility permission so it can read your selection and replace it.
3. **Select some text** and try **Fix Grammar**.

On Hyprland and Omarchy, Itzam can install its own shortcut and window rules from Settings.

## Pick your model

| Model | Download | Good for |
|---|---|---|
| Qwen 3.5 0.8B | 530 MB | Computers with less than 8 GB of RAM |
| Qwen 3.5 2B | 1.3 GB | Quick edits with a small download |
| **Gemma 4 E2B QAT** (default) | 2.6 GB | Speed and quality on 8 GB of RAM or more |
| Qwen 3.5 4B | 2.7 GB | Text with lots of formatting |
| Gemma 4 E4B QAT | 4.2 GB | The best corrections, at a slower speed |

Already have GGUF files on disk? Itzam looks in the usual shared folders so you can skip a second download. It also works with **Ollama** and **LM Studio**.

## Build it yourself

You need [Bun](https://bun.sh), [Rust](https://rustup.rs), and the [Tauri system dependencies](https://tauri.app/start/prerequisites/).

```bash
bun install
bun run tauri dev
```

Itzam uses Tauri v2 and Rust for the app, SolidJS for the interface, and [llama.cpp](https://github.com/ggml-org/llama.cpp) to run the models. Found a bug or have an idea? [Open an issue](https://github.com/cafali-com/itzam/issues).

## The name

Itzam comes from Itzamná, the Maya god of wisdom and writing.

## License

[GPL-3.0-or-later](LICENSE). Itzam is an independent project with no affiliation to Grammarly or Superhuman, the company behind Grammarly, Superhuman Go, and Superhuman Mail.
