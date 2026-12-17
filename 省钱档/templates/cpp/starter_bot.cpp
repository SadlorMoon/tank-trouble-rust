// Portable C++17 Bot Starter wired to sdk/tank_sim.dll + bundled nlohmann/json.hpp.
// Zero external dependencies (no .lib required; tank_sim.h loads tank_sim.dll at runtime).
//
// Compile examples (from package root):
//   MinGW g++ : g++ -O3 -std=c++17 -static -I sdk -I templates/cpp/include templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
//   Clang++   : clang++ -O3 -std=c++17 -I sdk -I templates/cpp/include templates/cpp/starter_bot.cpp -o my_cpp_bot.exe
//   MSVC cl   : cl /O2 /EHsc /std:c++17 /I sdk /I templates/cpp/include templates/cpp/starter_bot.cpp /Fe:my_cpp_bot.exe
//
// Run directly : ./bin/tank_arena.exe --bot "cmd:./my_cpp_bot.exe" --bot laika --rounds 5
// When freezing: copy sdk/tank_sim.dll beside your compiled .exe in your bot directory.

#include <cmath>
#include <iostream>
#include <string>
#include <vector>

#include "json.hpp"
#include "tank_sim.h"

using json = nlohmann::json;

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    // Load & warm up the zero-cheat native simulator once at startup (~0.03 ms/call).
    tank_sim::SimClient sim;
    sim.rules();

    constexpr double PI = 3.14159265358979323846;
    bool prev_fire = false;
    std::string line;

    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        json obs = json::parse(line, nullptr, false);
        if (obs.is_discarded()) continue;
        if (obs.value("type", "") == "end") break;
        if (obs.value("type", "") != "tick") continue;

        json out = {
            {"round", obs.value("round", 0)},
            {"tick", obs.value("tick", 0)},
            {"forward", false},
            {"backward", false},
            {"left", false},
            {"right", false},
            {"fire", false},
            {"thought", ""},
        };

        // Private self-only fields (live_bullets, my_frag, gatling, my_rc_missile, etc.) live in obs["me"].
        const int my_id = obs.value("my_id", 0);
        json me = json::object();
        if (obs.contains("tanks") && obs["tanks"].is_array()) {
            for (const auto& t : obs["tanks"]) {
                if (t.value("id", -1) == my_id) {
                    me = t;
                    break;
                }
            }
        }
        if (obs.contains("me") && obs["me"].is_object()) {
            me.update(obs["me"]);
        }

        if (!me.value("alive", false)) {
            prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        // Load visible observation into the simulator (supports trace_bullet / probe / step_n).
        sim.load_obs(line);

        // Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
        if (!me["team"].is_null() && obs.value("tick", -1) == 0) {
            out["say"] = "ready";
        }
        // Incoming teammate messages: obs.value("team_msgs", json::array())

        // Minimal placeholder movement (not a strategy): turn toward nearest enemy & safety-check shot.
        const double mx = me.value("x", 0.0);
        const double my = me.value("y", 0.0);
        const double angle_deg = me.value("angle", 0.0);
        double best_dist = 1e18;
        const json* target = nullptr;
        for (const auto& t : obs["tanks"]) {
            if (!t.value("alive", false) || t.value("id", -1) == my_id) continue;
            if (!me["team"].is_null() && t.contains("team") && t["team"] == me["team"]) continue;
            double d = std::hypot(t.value("x", 0.0) - mx, t.value("y", 0.0) - my);
            if (d < best_dist) {
                best_dist = d;
                target = &t;
            }
        }

        if (target) {
            double dx = target->value("x", 0.0) - mx;
            double dy = target->value("y", 0.0) - my;
            // Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
            double goal_deg = std::fmod(std::atan2(dx, -dy) * 180.0 / PI + 360.0, 360.0);
            double diff = std::fmod(goal_deg - angle_deg + 540.0, 360.0) - 180.0;
            out["left"] = diff < -6.0;
            out["right"] = diff > 6.0;
            out["forward"] = std::fabs(diff) < 40.0;

            bool safe_shot = false;
            if (std::fabs(diff) < 12.0 && !prev_fire) {
                double scale = obs["maze"].value("scale", 64.0);
                double rad = angle_deg * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                // trace_bullet_hit models normal bullets (bounced by shields -> hit_shield); special weapons pierce shields.
                auto tr = json::parse(sim.trace_bullet_hit(
                    mx + std::sin(rad) * muzzle,
                    my - std::cos(rad) * muzzle,
                    std::sin(rad) * speed,
                    -std::cos(rad) * speed,
                    my_id, 60, 250));
                safe_shot = !tr.contains("hit_tank") || tr["hit_tank"].is_null() || tr["hit_tank"].get<int>() != my_id;
            }
            out["fire"] = safe_shot;
            out["thought"] = safe_shot ? "试射" : "接敌";
            prev_fire = safe_shot;
        } else {
            prev_fire = false;
        }

        std::cout << out.dump() << '\n' << std::flush;
    }
    return 0;
}
