use std::{fs, io, path::Path};

fn add_sources(build: &mut cc::Build, dir: &Path, extension: &str) -> io::Result<()> {
    let mut paths: Vec<_> = fs::read_dir(dir)?
        .map(|entry| entry.map(|file| file.path()))
        .collect::<io::Result<_>>()?;
    paths.sort();
    for path in paths {
        if path.is_dir() {
            add_sources(build, &path, extension)?;
        } else if path.extension().is_some_and(|ext| ext == extension) {
            build.file(path);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_FAMILY")? == "wasm" {
        return Ok(());
    }
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=src/player.cpp");
    let tremor = Path::new("vendor/lib_vorbis/tremor");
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
        .include(tremor)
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
        "NOOGGENC",
        "NOMP3",
        "NOFLAC",
        "NOSOUND",
    ] {
        build.define(flag, None);
    }
    add_sources(&mut build, Path::new("vendor"), "cpp")?;
    build.file("src/player.cpp").try_compile("sunvox_player")?;

    let mut decoder = cc::Build::new();
    decoder
        .include(tremor)
        .warnings(false)
        .opt_level(3)
        .debug(false);
    add_sources(&mut decoder, tremor, "c")?;
    decoder.try_compile("sunvox_tremor")?;
    Ok(())
}
