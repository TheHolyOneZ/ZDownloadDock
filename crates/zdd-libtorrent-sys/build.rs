use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "src/defines.rs"]
mod defines;

use defines::defines;

const SPECIAL: [&str; 2] = ["crc32c.cpp", "bitfield.cpp"];
const LEFT_OUT: [&str; 3] = ["i2p_pex.cpp", "rtc_signaling.cpp", "rtc_stream.cpp"];

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=ZDD_NATIVE");
    let native = env::var_os("ZDD_NATIVE").map_or_else(|| PathBuf::from("../../native"), PathBuf::from);
    let (engine, boost) = (native.join("libtorrent"), native.join("boost"));
    if !engine.join("include").is_dir() || !boost.join("boost").is_dir() {
        return Err(format!("{} has no libtorrent and Boost. Run pnpm native first.", native.display()).into());
    }
    let crypto = env::vars()
        .find(|(name, _)| name.starts_with("DEP_AWS_LC_") && name.ends_with("_INCLUDE"))
        .map(|(_, path)| path)
        .ok_or("the crypto library did not say where its headers are")?;
    let windows = env::var("CARGO_CFG_TARGET_OS")? == "windows";

    let mut sources = Vec::new();
    for folder in ["src", "src/kademlia", "src/ed25519"] {
        collect(&engine.join(folder), &mut sources)?;
    }
    if !windows {
        sources.push(engine.join("deps/try_signal/try_signal.cpp"));
        sources.push(engine.join("deps/try_signal/signal_error_code.cpp"));
    }

    let (special, sources): (Vec<_>, Vec<_>) = sources
        .into_iter()
        .partition(|path| path.file_name().is_some_and(|name| SPECIAL.iter().any(|special| name == *special)));
    let mut accelerated = cc::Build::new();
    configure(&mut accelerated, &engine, &boost, &crypto, windows);
    if env::var("CARGO_CFG_TARGET_ARCH")? == "x86_64" {
        accelerated.flag_if_supported("-mcrc32").flag_if_supported("-mpopcnt");
    }
    accelerated.define("TORRENT_BUILDING_LIBRARY", None).files(special).compile("zdd-libtorrent-accelerated");

    let mut library = cc::Build::new();
    configure(&mut library, &engine, &boost, &crypto, windows);
    library.define("TORRENT_BUILDING_LIBRARY", None).files(sources).compile("zdd-libtorrent");

    let headers = [
        engine.join("include"),
        engine.join("deps/try_signal"),
        engine.join("deps/asio-gnutls/include"),
        boost,
        PathBuf::from(crypto),
    ];
    println!("cargo:headers={}", env::join_paths(headers)?.to_string_lossy());
    if windows {
        for name in ["bcrypt", "mswsock", "ws2_32", "iphlpapi", "crypt32", "dbghelp", "advapi32", "user32"] {
            println!("cargo:rustc-link-lib={name}");
        }
    }
    Ok(())
}

fn collect(folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if name.ends_with(".cpp") && !LEFT_OUT.contains(&name) {
            found.push(path);
        }
    }
    found.sort();
    Ok(())
}

fn configure(build: &mut cc::Build, engine: &Path, boost: &Path, crypto: &str, windows: bool) {
    build
        .cpp(true)
        .std("c++20")
        .warnings(false)
        .opt_level(2)
        .debug(false)
        .include(engine.join("include"))
        .include(engine.join("deps/try_signal"))
        .include(engine.join("deps/asio-gnutls/include"))
        .include(boost)
        .include(crypto);
    for (name, value) in defines(windows) {
        build.define(name, value);
    }
    if windows {
        build.flag_if_supported("/bigobj").flag_if_supported("/EHsc").flag_if_supported("/utf-8");
    } else {
        build.flag_if_supported("-fvisibility=hidden");
    }
}
