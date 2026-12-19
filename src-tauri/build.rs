fn main() {
    println!("cargo:rerun-if-changed=../ui");
    println!("cargo:rerun-if-changed=../.local/flow.zip");
    println!("cargo:rerun-if-changed=../.local/flow-route.zip");
    println!("cargo:rerun-if-changed=../.local/Xray-core.zip");
    println!("cargo:rerun-if-changed=../.local/mihomo.zip");
    tauri_build::build()
}
