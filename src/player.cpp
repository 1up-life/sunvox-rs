#include "sundog.h"
#include "sunvox_engine.h"

// The Rust owner serializes the lifetime of SunDog's process-wide state.
static sunvox_engine engine;
static bool files_ready, config_ready, engine_ready;
void slog(const char*, ...) {}

// Disabled host services still referenced by the module and project handlers.
void sundog_denormal_numbers_check() {}
int sundog_midi_client_open(sundog_midi_client*, sundog_engine*, sundog_sound*, const char*, uint32_t) { return -1; }
int sundog_midi_client_close(sundog_midi_client*) { return -1; }
int sundog_midi_client_open_port(sundog_midi_client*, const char*, const char*, uint32_t) { return -1; }
int sundog_midi_client_close_port(sundog_midi_client*, int) { return -1; }
void psynth_handle_midi_in_flags(uint, psynth_net*) {}
int psynth_set_ctl_midi_in(uint, uint, uint, uint, psynth_net*) { return -1; }
int sunvox_save_module_to_fd(int, sfs_file, uint32_t, sunvox_engine*, sunvox_save_state*) { return -1; }
int sunvox_save_proj_to_fd(sfs_file, uint32_t, sunvox_engine*) { return -1; }

extern "C" void sx_close() {
    // Rust also drops the lease on a failed or partial startup.
    if (engine_ready) sunvox_engine_close(&engine);
    if (config_ready) {
        sunvox_global_deinit();
        sconfig_deinit(nullptr);
    }
    if (files_ready) sfs_global_deinit();
    smem_global_deinit();
    stime_global_deinit();
    files_ready = config_ready = engine_ready = false;
}

extern "C" uint32_t sx_open(void* data, size_t bytes, int rate) {
    stime_global_init();
    smem_global_init();
    if (sfs_global_init()) return 0;
    files_ready = true;
    if (sconfig_init(nullptr)) return 0;
    config_ready = true;
    if (sunvox_global_init()) return 0;
    sunvox_engine_init(SUNVOX_FLAG_PLAYER_ONLY | SUNVOX_FLAG_NO_GUI |
        SUNVOX_FLAG_NO_SCOPE | SUNVOX_FLAG_NO_MIDI | SUNVOX_FLAG_ONE_THREAD |
        SUNVOX_FLAG_MAIN, rate, nullptr, nullptr, nullptr, nullptr, &engine);
    engine_ready = true;
    sfs_file file = sfs_open_in_memory(data, bytes);
    if (!file) return 0;
    int status = sunvox_load_proj_from_fd(file, 0, &engine);
    sfs_close(file);
    if (status) return 0;
    engine.stop_at_the_end_of_proj = false;
    sunvox_play(0, true, -1, &engine);
    return engine.proj_len;
}

extern "C" void sx_render(float* output, int frames) {
    sunvox_render_data block = {};
    block.buffer_type = sound_buffer_float32;
    block.buffer = output;
    block.frames = frames;
    block.channels = 2;
    block.out_time = stime_ticks();
    if (!sunvox_render_piece_of_sound(&block, &engine) || block.silence)
        memset(output, 0, sizeof(float) * 2 * frames);
}

extern "C" void sx_set_looping(bool enabled) {
    engine.stop_at_the_end_of_proj = !enabled;
}

extern "C" void sx_restart() {
    sunvox_play(0, true, -1, &engine);
}

extern "C" bool sx_finished() {
    return engine.playing == 0;
}
