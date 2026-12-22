fn main() {
    println!("cargo:rerun-if-changed=apps");
    tauri_build::build()
}
