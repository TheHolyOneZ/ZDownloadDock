use std::env;
use std::error::Error;

#[path = "../zdd-libtorrent-sys/src/defines.rs"]
mod defines;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=src/bridge.cpp");
    println!("cargo:rerun-if-changed=src/bridge.h");
    println!("cargo:rerun-if-changed=src/ffi.rs");
    let headers = env::var_os("DEP_ZDD_LIBTORRENT_HEADERS").ok_or("libtorrent did not say where its headers are")?;
    let windows = env::var("CARGO_CFG_TARGET_OS")? == "windows";
    let mut bridge = cxx_build::bridge("src/ffi.rs");
    bridge.std("c++20").warnings(false).opt_level(2).debug(false).include("src");
    for path in env::split_paths(&headers) {
        bridge.include(path);
    }
    for (name, value) in defines::defines(windows) {
        bridge.define(name, value);
    }
    if windows {
        bridge.flag_if_supported("/bigobj").flag_if_supported("/EHsc").flag_if_supported("/utf-8");
    }
    bridge.file("src/bridge.cpp").compile("zdd-torrent-bridge");
    Ok(())
}
