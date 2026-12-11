fn main() {
    println!("cargo:rerun-if-changed=icons/tray-template.png");
    println!("cargo:rerun-if-changed=icons/icon.png");
    tauri_build::build()
}
