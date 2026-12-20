fn main() {
    println!("cargo:rerun-if-env-changed=PLAYSPACE_ANALYTICS_URL");
    println!("cargo:rerun-if-env-changed=PLAYSPACE_ANALYTICS_HEARTBEAT_SECONDS");
    println!("cargo:rerun-if-env-changed=PLAYSPACE_DESIGN_SECONDARY_PUBLIC_KEY");
    tauri_build::build()
}
