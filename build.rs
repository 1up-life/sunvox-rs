use std::{fs, path::Path};

fn add_sources(build: &mut cc::Build, dir: &Path) {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            add_sources(build, &path);
        } else if path.extension().is_some_and(|ext| ext == "cpp") {
            build.file(path);
        }
    }
}

fn main() {
    if std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap() == "wasm" {
        return;
    }
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=src/player.cpp");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .opt_level(3)
        .debug(false)
        .warnings(false)
        .flag_if_supported("-ffast-math")
        .include("vendor/lib_sundog")
        .include("vendor/lib_sunvox")
        .include("vendor/lib_dsp")
        .define("CPUMARK", "0")
        .define("MIN_SAMPLE_RATE", "44100");
    for flag in [
        "NOMAIN",
        "NOGUI",
        "NDEBUG",
        "SUNVOX_LIB",
        "PS_STYPE_FLOAT32",
        "COLOR32BITS",
        "NOVIDEO",
        "NOVCAP",
        "NOLIST",
        "NOFILEUTILS",
        "NOIMAGEFORMATS",
        "NOMIDI",
        "NOOGG",
        "NOMP3",
        "NOFLAC",
        "NOSOUND",
    ] {
        build.define(flag, None);
    }
    add_sources(&mut build, Path::new("vendor"));
    build.file("src/player.cpp").compile("sunvox_player");
}
