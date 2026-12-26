// Prevents additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Fast-path CLI trigger for Hyprland / Omarchy keybinds:
    //   bindd = SUPER SHIFT, G, Itzam Rewrite, exec, itzam --trigger
    // Pings the running instance over `$XDG_RUNTIME_DIR/itzam.sock` in <1 ms.
    #[cfg(target_os = "linux")]
    if std::env::args().any(|a| a == "--trigger" || a == "trigger") {
        if itzam_lib::platform::linux::send_trigger_to_running_instance() {
            return;
        }
    } else if itzam_lib::platform::linux::show_settings_in_running_instance() {
        // Opening Itzam again brings up the running copy instead of starting another.
        return;
    }

    itzam_lib::run()
}
