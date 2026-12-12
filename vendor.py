"""Reproduce the playback subset from the official SunVox 2.1.4d SDK."""
import hashlib
from pathlib import Path
import re
import sys
import zipfile

DEST = Path(__file__).parent / "vendor"
SHA256 = "abe851de9d65a10e06673bf33257154591a2ff63ad2bb298488a5941cc5f4057"

# Includes the synths used inside the pad and clap MetaModules.
MODULES = set("""
    generator generator2 drumsynth fm2 sampler spectravoice
    compressor distortion echo eq filter lfo reverb vibrato
    metamodule multisynth sound2ctl
""".split())


def extract(path, text):
    # Keep the three module groups and their separator entries.
    if path == "lib_sunvox/sunvox_engine.cpp":
        text = re.sub(r"^    &psynth_(\w+),\n",
                      lambda m: m[0] if m[1] in MODULES else "", text, flags=re.M)
    if path == "lib_sunvox/sunvox_engine_load_proj.cpp":
        # Drop the fallback MIDI and XM importers.
        text = text[:text.index('#include "midi_file/')] + text[text.index("static bool check_signature"):]
        text = text[:text.index("struct midi_bpm")] + text[text.index("int sunvox_load_proj_from_fd"):]
        text = (text[:text.index("    xm_song* xm")] + "    if( !check_signature( f ) ) return -1;\n"
                + text[text.index("    sunvox_load_state* st"):])
        text = text[:text.index("    if( xm )")] + text[text.index("    while( loading )"):]
    if path.endswith("/psynths_sampler.cpp"):
        # Sampler input recording and its worker thread are unavailable.
        text = text.replace('#include "psynths_sampler_gui.h"', '#define sampler_rec(...) ((void)0)')
    if path == "lib_sundog/thread/thread.cpp":
        # Its only JNI call is already disabled by NOMAIN.
        text = text.replace('#ifdef OS_ANDROID\n    #include "main/android/sundog_bridge.h"\n#endif\n', '')
    if path == "lib_sundog/file/file.cpp":
        # Only in-memory file descriptors. No disk probes, paths or file creation.
        text = text[:text.index('#include "sundog.h"')] + '#include "sundog.h"\n' + (
            text[text.index("#if HEAPSIZE <= 16"):text.index("// Local system disks")]
            + """
int sfs_global_init() { return smutex_init(&g_sfs_mutex, 0); }
int sfs_global_deinit() { return smutex_destroy(&g_sfs_mutex); }
sfs_file sfs_open(sundog_engine*, const char*, const char*) { return 0; }
int64_t sfs_get_file_size(const char*, int* err) { if (err) *err = -1; return 0; }
"""
            + text[text.index("char* sfs_get_filename_path"):text.index("static bool sfs_is_vfs")]
            + text[text.index("int sfs_close("):text.index("int sfs_remove(")]
        )
    out = DEST / path
    out.parent.mkdir(parents=True, exist_ok=True)
    text = re.sub(r"^[ \t]+", lambda m: m[0].expandtabs(), text, flags=re.M)
    out.write_bytes(("\n".join(line.rstrip() for line in text.splitlines()).rstrip() + "\n").encode())


def main(archive):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise ValueError("expected sunvox_lib-2.1.4d.zip")
    files = """
        lib_sunvox/LICENSE lib_sunvox/sunvox_engine.h lib_sundog/sundog.h
        lib_sundog/sound/sound.h lib_sundog/log/log.h lib_sundog/main/main.h
        lib_sundog/wm/wm.h lib_sundog/wm/wm_struct.h lib_sundog/wm/regions/devrgn.h
        lib_sundog/docs/license/devrgn.txt lib_sundog/docs/license/sundog.txt
        lib_dsp/dsp.h lib_dsp/dsp_functions.cpp lib_dsp/dsp_tables.cpp
        lib_sundog/file/file_format.cpp lib_sundog/file/file_format_rw.cpp
    """.split()
    for directory in ("file", "memory", "misc", "thread", "time"):
        files.extend(f"lib_sundog/{directory}/{directory}.{ext}" for ext in ("h", "cpp"))
    files.extend(f"lib_sunvox/sunvox_engine{name}.cpp" for name in
                 ("", "_audio_callback", "_export", "_load_proj", "_patterns", "_load_module"))
    files.extend(f"lib_sunvox/psynth/psynth{name}.h" for name in (
        "", "_net", "_dsp", "_strings", "_gui_utils", "_freq_table",
        "s_adsr", "s_dc_blocker", "s_metamodule", "s_sampler"))
    files.extend(f"lib_sunvox/psynth/psynth_{name}.cpp" for name in ("net", "strings", "dsp"))
    # FMX and Reverb also use the envelope and DC filter helpers.
    files.extend(f"lib_sunvox/psynth/psynths_{name}.cpp"
                 for name in sorted(MODULES | {"adsr", "dc_blocker"}))
    with zipfile.ZipFile(archive) as sdk:
        files.extend(f.removeprefix("sunvox_lib/") for f in sdk.namelist()
                     if f.startswith("sunvox_lib/sunvox_lib/docs/license/") and f.endswith(".txt"))
        for path in files:
            extract(path, sdk.read("sunvox_lib/" + path).decode())


if __name__ == "__main__":
    main(Path(sys.argv[1]))
