// Tank Trouble (Pure-4399 v4.0) — Language-Agnostic Native Physics Simulator C/C++ Header
// Zero external dependencies, no .lib required (runtime loads tank_sim.dll / libtank_sim.so).
//
// C++17 quick start:
//   #include "tank_sim.h"
//   tank_sim::SimClient sim;              // auto-locates tank_sim.dll beside exe or in sdk/
//   std::string rules_json = sim.rules();
//   sim.load_obs(obs_json_line);
//   std::string state_json = sim.step({0x11, 0x00});
//   std::string trace_json = sim.trace_bullet(x, y, vx, vy, my_id, 60, 250);
//
// When freezing a C/C++ bot, copy tank_sim.dll beside your compiled .exe so SimClient() finds it.

#ifndef TANK_SIM_H
#define TANK_SIM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef uint32_t (*tank_sim_abi_version_fn)(void);
typedef uint8_t* (*tank_sim_alloc_fn)(size_t len);
typedef void     (*tank_sim_dealloc_fn)(uint8_t* ptr, size_t len);
typedef const uint8_t* (*tank_sim_out_ptr_fn)(void);
typedef uint32_t (*tank_sim_out_len_fn)(void);
typedef uint32_t (*tank_sim_rules_json_fn)(void);
typedef uint32_t (*tank_sim_load_obs_fn)(const uint8_t* ptr, size_t len);
typedef uint32_t (*tank_sim_save_slot_fn)(uint32_t slot);
typedef uint32_t (*tank_sim_restore_slot_fn)(uint32_t slot);
typedef uint32_t (*tank_sim_step_fn)(const uint8_t* ptr, size_t len);
typedef uint32_t (*tank_sim_step_n_fn)(const uint8_t* ptr, size_t len, uint32_t ticks);
typedef uint32_t (*tank_sim_state_json_fn)(void);
typedef uint32_t (*tank_sim_trace_bullet_fn)(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks);
typedef uint32_t (*tank_sim_trace_bullet_aged_fn)(double x, double y, double vx, double vy, int32_t owner, uint32_t max_ticks, uint32_t ticks_left);
typedef uint32_t (*tank_sim_probe_fn)(const uint8_t* ptr, size_t len, uint32_t stride, uint32_t ticks, int32_t watch);

#ifdef __cplusplus
} // extern "C"

#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#if defined(_WIN32)
#  ifndef NOMINMAX
#    define NOMINMAX
#  endif
#  ifndef WIN32_LEAN_AND_MEAN
#    define WIN32_LEAN_AND_MEAN
#  endif
#  include <windows.h>
#else
#  include <dlfcn.h>
#  include <unistd.h>
#endif

namespace tank_sim {

class SimClient {
public:
    explicit SimClient(const std::string& explicit_path = "") {
        std::vector<std::string> candidates;
        if (!explicit_path.empty()) {
            candidates.push_back(explicit_path);
        } else {
            const std::string lib = default_lib_name();
            const std::string exe_dir = executable_dir();
            if (!exe_dir.empty()) {
                candidates.push_back(exe_dir + "/" + lib);
                candidates.push_back(exe_dir + "/sdk/" + lib);
                candidates.push_back(exe_dir + "/../../sdk/" + lib);
            }
            candidates.push_back(lib);
            candidates.push_back("sdk/" + lib);
            candidates.push_back("../../sdk/" + lib);
        }

        for (const auto& cand : candidates) {
            if (try_load(cand)) {
                loaded_path_ = cand;
                break;
            }
        }
        if (!handle_) {
            throw std::runtime_error(
                "tank_sim::SimClient: failed to load " + default_lib_name() +
                " (copy tank_sim.dll beside your bot executable or into sdk/)");
        }
        bind_symbols();
    }

    ~SimClient() {
        close_handle();
    }

    SimClient(const SimClient&) = delete;
    SimClient& operator=(const SimClient&) = delete;

    const std::string& loaded_path() const { return loaded_path_; }

    uint32_t abi_version() const { return fn_abi_version_(); }

    std::string rules() const {
        fn_rules_json_();
        return read_out();
    }

    std::string load_obs(std::string_view obs_json) const {
        const auto* ptr = reinterpret_cast<const uint8_t*>(obs_json.data());
        uint32_t ok = fn_load_obs_(ptr, obs_json.size());
        std::string out = read_out();
        if (ok != 1) {
            throw std::runtime_error("sim_load_obs failed: " + out);
        }
        return out;
    }

    bool save_slot(uint32_t slot) const { return fn_save_slot_(slot) == 1; }
    bool restore_slot(uint32_t slot) const { return fn_restore_slot_(slot) == 1; }

    // IMPORTANT: keys[i] controls obs["tanks"][i] (list index, NOT tank["id"]).
    std::string step(const std::vector<uint8_t>& keys) const {
        std::vector<uint8_t> masked(keys.size());
        for (size_t i = 0; i < keys.size(); ++i) masked[i] = keys[i] & 0x1F;
        fn_step_(masked.empty() ? nullptr : masked.data(), masked.size());
        return read_out();
    }

    std::string step_n(const std::vector<uint8_t>& keys, uint32_t ticks) const {
        std::vector<uint8_t> masked(keys.size());
        for (size_t i = 0; i < keys.size(); ++i) masked[i] = keys[i] & 0x1F;
        fn_step_n_(masked.empty() ? nullptr : masked.data(), masked.size(), ticks);
        return read_out();
    }

    std::string state() const {
        fn_state_json_();
        return read_out();
    }

    std::string trace_bullet(
        double x, double y, double vx, double vy,
        int32_t owner = -1, uint32_t max_ticks = 120, uint32_t ticks_left = 250) const {
        if (ticks_left == 250) {
            fn_trace_bullet_(x, y, vx, vy, owner, max_ticks);
        } else {
            if (!fn_trace_bullet_aged_) {
                throw std::runtime_error("sim_trace_bullet_aged not available (needs sim_abi_version >= 3)");
            }
            fn_trace_bullet_aged_(x, y, vx, vy, owner, max_ticks, ticks_left);
        }
        return read_out();
    }

    // Lightweight variant of trace_bullet: omits `points` for fast multi-angle sweeps.
    std::string trace_bullet_hit(
        double x, double y, double vx, double vy,
        int32_t owner = -1, uint32_t max_ticks = 120, uint32_t ticks_left = 250) const {
        if (ticks_left == 250 && fn_trace_bullet_hit_) {
            fn_trace_bullet_hit_(x, y, vx, vy, owner, max_ticks);
            return read_out();
        }
        if (ticks_left != 250 && fn_trace_bullet_aged_hit_) {
            fn_trace_bullet_aged_hit_(x, y, vx, vy, owner, max_ticks, ticks_left);
            return read_out();
        }
        return trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left);
    }

    // Raw packed plans: num_plans * ticks * stride bytes (indexed by obs["tanks"] list order, NOT tank["id"]; `watch` is tank["id"]).
    std::string probe_raw(const std::vector<uint8_t>& packed_plans,
                          uint32_t stride, uint32_t ticks, int32_t watch = -1) const {
        if (!fn_probe_) {
            throw std::runtime_error("sim_probe not available (needs sim_abi_version >= 2)");
        }
        std::vector<uint8_t> masked(packed_plans.size());
        for (size_t i = 0; i < packed_plans.size(); ++i) masked[i] = packed_plans[i] & 0x1F;
        fn_probe_(masked.empty() ? nullptr : masked.data(), masked.size(), stride, ticks, watch);
        return read_out();
    }

private:
#if defined(_WIN32)
    HMODULE handle_ = nullptr;
#else
    void* handle_ = nullptr;
#endif
    std::string loaded_path_;

    tank_sim_abi_version_fn fn_abi_version_ = nullptr;
    tank_sim_out_ptr_fn fn_out_ptr_ = nullptr;
    tank_sim_out_len_fn fn_out_len_ = nullptr;
    tank_sim_rules_json_fn fn_rules_json_ = nullptr;
    tank_sim_load_obs_fn fn_load_obs_ = nullptr;
    tank_sim_save_slot_fn fn_save_slot_ = nullptr;
    tank_sim_restore_slot_fn fn_restore_slot_ = nullptr;
    tank_sim_step_fn fn_step_ = nullptr;
    tank_sim_step_n_fn fn_step_n_ = nullptr;
    tank_sim_state_json_fn fn_state_json_ = nullptr;
    tank_sim_trace_bullet_fn fn_trace_bullet_ = nullptr;
    tank_sim_trace_bullet_aged_fn fn_trace_bullet_aged_ = nullptr;
    tank_sim_trace_bullet_fn fn_trace_bullet_hit_ = nullptr;
    tank_sim_trace_bullet_aged_fn fn_trace_bullet_aged_hit_ = nullptr;
    tank_sim_probe_fn fn_probe_ = nullptr;

    static std::string default_lib_name() {
#if defined(_WIN32)
        return "tank_sim.dll";
#elif defined(__APPLE__)
        return "libtank_sim.dylib";
#else
        return "libtank_sim.so";
#endif
    }

    static std::string executable_dir() {
#if defined(_WIN32)
        char buf[MAX_PATH];
        DWORD len = GetModuleFileNameA(nullptr, buf, MAX_PATH);
        if (len == 0 || len >= MAX_PATH) return "";
        std::string full(buf, len);
        size_t pos = full.find_last_of("\\/");
        return pos == std::string::npos ? "" : full.substr(0, pos);
#else
        char buf[4096];
        ssize_t len = readlink("/proc/self/exe", buf, sizeof(buf) - 1);
        if (len <= 0) return "";
        std::string full(buf, static_cast<size_t>(len));
        size_t pos = full.find_last_of('/');
        return pos == std::string::npos ? "" : full.substr(0, pos);
#endif
    }

    bool try_load(const std::string& path) {
#if defined(_WIN32)
        handle_ = LoadLibraryA(path.c_str());
        return handle_ != nullptr;
#else
        handle_ = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
        return handle_ != nullptr;
#endif
    }

    void close_handle() {
        if (!handle_) return;
#if defined(_WIN32)
        FreeLibrary(handle_);
#else
        dlclose(handle_);
#endif
        handle_ = nullptr;
    }

    template <typename Fn>
    Fn load_sym(const char* name, bool required = true) const {
#if defined(_WIN32)
        FARPROC p = GetProcAddress(handle_, name);
#else
        void* p = dlsym(handle_, name);
#endif
        if (!p && required) {
            throw std::runtime_error(std::string("tank_sim: missing symbol ") + name);
        }
        return reinterpret_cast<Fn>(p);
    }

    void bind_symbols() {
        fn_abi_version_ = load_sym<tank_sim_abi_version_fn>("sim_abi_version");
        fn_out_ptr_ = load_sym<tank_sim_out_ptr_fn>("sim_out_ptr");
        fn_out_len_ = load_sym<tank_sim_out_len_fn>("sim_out_len");
        fn_rules_json_ = load_sym<tank_sim_rules_json_fn>("sim_rules_json");
        fn_load_obs_ = load_sym<tank_sim_load_obs_fn>("sim_load_obs");
        fn_save_slot_ = load_sym<tank_sim_save_slot_fn>("sim_save_slot");
        fn_restore_slot_ = load_sym<tank_sim_restore_slot_fn>("sim_restore_slot");
        fn_step_ = load_sym<tank_sim_step_fn>("sim_step");
        fn_step_n_ = load_sym<tank_sim_step_n_fn>("sim_step_n");
        fn_state_json_ = load_sym<tank_sim_state_json_fn>("sim_state_json");
        fn_trace_bullet_ = load_sym<tank_sim_trace_bullet_fn>("sim_trace_bullet");
        fn_trace_bullet_aged_ = load_sym<tank_sim_trace_bullet_aged_fn>("sim_trace_bullet_aged", false);
        fn_trace_bullet_hit_ = load_sym<tank_sim_trace_bullet_fn>("sim_trace_bullet_hit", false);
        fn_trace_bullet_aged_hit_ = load_sym<tank_sim_trace_bullet_aged_fn>("sim_trace_bullet_aged_hit", false);
        fn_probe_ = load_sym<tank_sim_probe_fn>("sim_probe", false);
    }

    std::string read_out() const {
        uint32_t n = fn_out_len_();
        if (n == 0) return "{}";
        const uint8_t* ptr = fn_out_ptr_();
        if (!ptr) return "{}";
        return std::string(reinterpret_cast<const char*>(ptr), n);
    }
};

} // namespace tank_sim

#endif // __cplusplus
#endif // TANK_SIM_H
