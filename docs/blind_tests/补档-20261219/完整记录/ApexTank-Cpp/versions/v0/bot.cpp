#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <iostream>
#include <queue>
#include <string>
#include <vector>

#include "json.hpp"
#include "tank_sim.h"

using json = nlohmann::json;

namespace {

constexpr double PI = 3.14159265358979323846;

inline double norm_deg(double a) {
    double r = std::fmod(a, 360.0);
    if (r < 0.0) r += 360.0;
    return r;
}

inline double angle_diff(double target, double current) {
    double d = std::fmod(target - current + 540.0, 360.0) - 180.0;
    return d;
}

struct MazeGrid {
    int w = 0;
    int h = 0;
    double scale = 64.0;
    double wall_thickness = 8.0;
    // blocked[y * w + x]: bit 0=N, 1=E, 2=S, 3=W
    std::vector<uint8_t> blocked;

    void build(const json& maze_json) {
        w = maze_json.value("width", 1);
        h = maze_json.value("height", 1);
        scale = maze_json.value("scale", 64.0);
        wall_thickness = maze_json.value("wall_thickness", 8.0);
        blocked.assign(w * h, 0);
        for (int x = 0; x < w; ++x) {
            blocked[0 * w + x] |= 1;          // N border
            blocked[(h - 1) * w + x] |= 4;    // S border
        }
        for (int y = 0; y < h; ++y) {
            blocked[y * w + 0] |= 8;          // W border
            blocked[y * w + (w - 1)] |= 2;    // E border
        }
        if (maze_json.contains("walls") && maze_json["walls"].is_array()) {
            for (const auto& seg : maze_json["walls"]) {
                if (!seg.is_array() || seg.size() < 4) continue;
                int x1 = static_cast<int>(std::llround(seg[0].get<double>() / scale));
                int y1 = static_cast<int>(std::llround(seg[1].get<double>() / scale));
                int x2 = static_cast<int>(std::llround(seg[2].get<double>() / scale));
                int y2 = static_cast<int>(std::llround(seg[3].get<double>() / scale));
                if (y1 == y2) {
                    int y = y1;
                    int xa = std::max(0, std::min(x1, x2));
                    int xb = std::min(w, std::max(x1, x2));
                    for (int x = xa; x < xb; ++x) {
                        if (y > 0 && y <= h) blocked[(y - 1) * w + x] |= 4;
                        if (y >= 0 && y < h) blocked[y * w + x] |= 1;
                    }
                } else if (x1 == x2) {
                    int x = x1;
                    int ya = std::max(0, std::min(y1, y2));
                    int yb = std::min(h, std::max(y1, y2));
                    for (int y = ya; y < yb; ++y) {
                        if (x > 0 && x <= w) blocked[y * w + (x - 1)] |= 2;
                        if (x >= 0 && x < w) blocked[y * w + x] |= 8;
                    }
                }
            }
        }
    }

    int cell_of(double wx, double wy) const {
        int gx = std::clamp(static_cast<int>(std::floor(wx / scale)), 0, w - 1);
        int gy = std::clamp(static_cast<int>(std::floor(wy / scale)), 0, h - 1);
        return gy * w + gx;
    }

    // Returns distances from `src_cell` and parent cell to reconstruct path.
    void bfs(int src_cell, std::vector<int>& dist, std::vector<int>& parent) const {
        int n = w * h;
        dist.assign(n, -1);
        parent.assign(n, -1);
        if (src_cell < 0 || src_cell >= n) return;
        std::queue<int> q;
        dist[src_cell] = 0;
        q.push(src_cell);
        static constexpr int dx[4] = {0, 1, 0, -1};
        static constexpr int dy[4] = {-1, 0, 1, 0};
        while (!q.empty()) {
            int u = q.front();
            q.pop();
            int ux = u % w;
            int uy = u / w;
            uint8_t b = blocked[u];
            for (int d = 0; d < 4; ++d) {
                if (b & (1 << d)) continue;
                int vx = ux + dx[d];
                int vy = uy + dy[d];
                if (vx < 0 || vx >= w || vy < 0 || vy >= h) continue;
                int v = vy * w + vx;
                if (dist[v] == -1) {
                    dist[v] = dist[u] + 1;
                    parent[v] = u;
                    q.push(v);
                }
            }
        }
    }

    // Next cell along shortest path from src_cell to dst_cell
    int next_step(int src_cell, int dst_cell, const std::vector<int>& parent) const {
        if (src_cell == dst_cell || dst_cell < 0 || dst_cell >= w * h) return src_cell;
        if (parent[dst_cell] == -1) return src_cell;
        int cur = dst_cell;
        while (parent[cur] != -1 && parent[cur] != src_cell) {
            cur = parent[cur];
        }
        return cur;
    }
};

struct BulletTraceResult {
    bool ok = false;
    int hit_tank = -1;
    bool has_hit_tank = false;
    bool hit_shield = false;
    bool expired = false;
    int ticks = 0;
    int bounces = 0;
};

BulletTraceResult parse_trace(const std::string& s) {
    BulletTraceResult r;
    auto j = json::parse(s, nullptr, false);
    if (j.is_discarded()) return r;
    r.ok = j.value("ok", false);
    if (j.contains("hit_tank") && !j["hit_tank"].is_null()) {
        r.has_hit_tank = true;
        r.hit_tank = j["hit_tank"].get<int>();
    }
    r.hit_shield = j.value("hit_shield", false);
    r.expired = j.value("expired", false);
    r.ticks = j.value("ticks", 0);
    r.bounces = j.value("bounces", 0);
    return r;
}

} // namespace

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    tank_sim::SimClient sim;
    sim.rules();

    MazeGrid maze;
    int last_round = -1;
    bool prev_fire = false;
    bool warmed_up = false;
    int last_thought_tick = -100;
    std::string last_thought;
    int last_say_tick = -100;
    int ticks_since_bullet_fire = 100;

    std::string line;
    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        json obs = json::parse(line, nullptr, false);
        if (obs.is_discarded()) continue;
        const std::string type = obs.value("type", "");
        if (type == "end") break;
        if (type != "tick") continue;

        const int round = obs.value("round", 0);
        const int tick = obs.value("tick", 0);
        if (round != last_round) {
            last_round = round;
            maze.build(obs["maze"]);
            prev_fire = false;
            last_thought_tick = -100;
            last_thought.clear();
            last_say_tick = -100;
            ticks_since_bullet_fire = 100;
        }

        const int my_id = obs.value("my_id", 0);
        const auto& tanks = obs["tanks"];
        int num_tanks = static_cast<int>(tanks.size());
        int my_idx = -1;
        json me = json::object();
        for (int i = 0; i < num_tanks; ++i) {
            if (tanks[i].value("id", -1) == my_id) {
                my_idx = i;
                me = tanks[i];
                break;
            }
        }
        if (obs.contains("me") && obs["me"].is_object()) {
            me.update(obs["me"]);
        }

        json out = {
            {"round", round},
            {"tick", tick},
            {"forward", false},
            {"backward", false},
            {"left", false},
            {"right", false},
            {"fire", false}
        };

        if (!me.value("alive", false) || my_idx < 0) {
            prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        sim.load_obs(line);
        if (!warmed_up) {
            warmed_up = true;
            sim.trace_bullet_hit(me.value("x", 0.0), me.value("y", 0.0), 1.0, 0.0, my_id, 20, 250);
            std::vector<uint8_t> dummy(num_tanks * 5, 0);
            sim.probe_raw(dummy, num_tanks, 5, my_id);
        }

        const bool has_team = me.contains("team") && !me["team"].is_null();
        const int my_team = has_team ? me["team"].get<int>() : -1;
        auto is_ally = [&](const json& t) -> bool {
            int tid = t.value("id", -1);
            if (tid == my_id) return true;
            if (!has_team) return false;
            return t.contains("team") && !t["team"].is_null() && t["team"].get<int>() == my_team;
        };

        const double mx = me.value("x", 0.0);
        const double my = me.value("y", 0.0);
        const double angle_deg = me.value("angle", 0.0);
        const double scale = maze.scale;
        const double unit = scale / 50.0;
        const std::string weapon = me.value("weapon", "bullet");

        ticks_since_bullet_fire++;

        // BFS from my current cell
        int my_cell = maze.cell_of(mx, my);
        std::vector<int> dist, parent;
        maze.bfs(my_cell, dist, parent);

        // Find nearest alive enemy by maze distance (fallback Euclidean)
        int best_enemy_idx = -1;
        int best_maze_d = 1e9;
        double best_euclid = 1e18;
        for (int i = 0; i < num_tanks; ++i) {
            if (!tanks[i].value("alive", false) || is_ally(tanks[i])) continue;
            int ec = maze.cell_of(tanks[i].value("x", 0.0), tanks[i].value("y", 0.0));
            int md = (ec >= 0 && ec < (int)dist.size() && dist[ec] >= 0) ? dist[ec] : 999999;
            double ed = std::hypot(tanks[i].value("x", 0.0) - mx, tanks[i].value("y", 0.0) - my);
            if (md < best_maze_d || (md == best_maze_d && ed < best_euclid)) {
                best_maze_d = md;
                best_euclid = ed;
                best_enemy_idx = i;
            }
        }

        // Check if there is a reachable crate worth grabbing
        int goal_cell = my_cell;
        double goal_wx = mx;
        double goal_wy = my;
        std::string mode_thought = "接敌";

        if (best_enemy_idx >= 0) {
            goal_wx = tanks[best_enemy_idx].value("x", mx);
            goal_wy = tanks[best_enemy_idx].value("y", my);
            goal_cell = maze.cell_of(goal_wx, goal_wy);
        }

        if (weapon == "bullet" && obs.contains("crates") && obs["crates"].is_array()) {
            int best_crate_d = 1e9;
            for (const auto& c : obs["crates"]) {
                int cc = maze.cell_of(c.value("x", 0.0), c.value("y", 0.0));
                if (cc >= 0 && cc < (int)dist.size() && dist[cc] >= 0 && dist[cc] < best_crate_d && dist[cc] <= 6) {
                    best_crate_d = dist[cc];
                    goal_cell = cc;
                    goal_wx = c.value("x", mx);
                    goal_wy = c.value("y", my);
                    mode_thought = "夺箱";
                }
            }
        }

        // Compute steering waypoint
        double target_wx = goal_wx;
        double target_wy = goal_wy;
        if (goal_cell != my_cell) {
            int nxt = maze.next_step(my_cell, goal_cell, parent);
            int nx = nxt % maze.w;
            int ny = nxt / maze.w;
            target_wx = (nx + 0.5) * scale;
            target_wy = (ny + 0.5) * scale;
        }

        double dx = target_wx - mx;
        double dy = target_wy - my;
        double goal_deg = norm_deg(std::atan2(dx, -dy) * 180.0 / PI);
        double diff = angle_diff(goal_deg, angle_deg);

        bool go_fwd = std::fabs(diff) < 45.0;
        bool go_bwd = false;
        bool go_left = diff < -5.0;
        bool go_right = diff > 5.0;
        bool want_fire = false;

        // Check aiming shot using sim.trace_bullet_hit
        double rad = angle_deg * PI / 180.0;
        double muzzle = 0.28125 * scale;
        double bspeed = 4.5 * unit;
        double bx = mx + std::sin(rad) * muzzle;
        double by = my - std::cos(rad) * muzzle;
        double vx = std::sin(rad) * bspeed;
        double vy = -std::cos(rad) * bspeed;

        if (weapon == "bullet") {
            if (!prev_fire && me.value("live_bullets", 0) < me.value("max_bullets", 5)) {
                auto tr = parse_trace(sim.trace_bullet_hit(bx, by, vx, vy, my_id, 85, 250));
                if (tr.ok && tr.has_hit_tank) {
                    bool hits_ally = false;
                    for (const auto& t : tanks) {
                        if (t.value("id", -1) == tr.hit_tank && is_ally(t)) {
                            hits_ally = true;
                            break;
                        }
                    }
                    if (!hits_ally && !tr.hit_shield) {
                        want_fire = true;
                    }
                }
            }
        } else if (weapon == "laser") {
            if (!prev_fire && best_enemy_idx >= 0 && std::fabs(diff) < 8.0 && best_maze_d <= 3) {
                want_fire = true;
            }
        } else if (weapon == "gatling") {
            if (best_enemy_idx >= 0 && std::fabs(diff) < 25.0) {
                want_fire = true;
            }
        } else {
            if (!prev_fire && best_enemy_idx >= 0 && std::fabs(diff) < 20.0) {
                want_fire = true;
            }
        }

        // Prevent shooting own bullet right after firing normal bullet
        if (weapon == "bullet" && ticks_since_bullet_fire <= 2) {
            go_fwd = false;
        }

        // Probe candidate movement actions with sim_probe to avoid incoming bullets!
        uint8_t base_move = (go_fwd ? 1 : 0) | (go_bwd ? 2 : 0) | (go_left ? 4 : 0) | (go_right ? 8 : 0);
        std::array<uint8_t, 9> cands = {
            base_move,
            uint8_t(1), uint8_t(2), uint8_t(1 | 4), uint8_t(1 | 8),
            uint8_t(2 | 4), uint8_t(2 | 8), uint8_t(4), uint8_t(8)
        };
        const int P_TICKS = 14;
        std::vector<uint8_t> plans(cands.size() * P_TICKS * num_tanks, 0);
        for (size_t p = 0; p < cands.size(); ++p) {
            for (int t = 0; t < P_TICKS; ++t) {
                uint8_t act = cands[p];
                if (t == 0 && want_fire) act |= 16;
                plans[(p * P_TICKS + t) * num_tanks + my_idx] = act;
            }
        }
        auto pr_json = json::parse(sim.probe_raw(plans, num_tanks, P_TICKS, my_id), nullptr, false);
        int chosen_plan = 0;
        if (!pr_json.is_discarded() && pr_json.value("ok", false) && pr_json.contains("results")) {
            const auto& res = pr_json["results"];
            int best_hit_tick = -1; // -1 means survived all P_TICKS
            for (size_t p = 0; p < res.size() && p < cands.size(); ++p) {
                if (res[p]["hit_tick"].is_null()) {
                    chosen_plan = static_cast<int>(p);
                    best_hit_tick = 9999;
                    break;
                }
                int ht = res[p]["hit_tick"].get<int>();
                if (ht > best_hit_tick) {
                    best_hit_tick = ht;
                    chosen_plan = static_cast<int>(p);
                }
            }
            if (chosen_plan != 0) {
                mode_thought = "闪避";
            }
        }

        uint8_t final_act = cands[chosen_plan];
        if (chosen_plan != 0 && want_fire && weapon == "bullet") {
            // Re-check safety if dodging changed firing safety? Keep fire only if plan 0 or safe
            want_fire = false;
        }
        if (want_fire) {
            final_act |= 16;
            if (weapon == "bullet") ticks_since_bullet_fire = 0;
        }

        out["forward"] = (final_act & 1) != 0;
        out["backward"] = (final_act & 2) != 0;
        out["left"] = (final_act & 4) != 0;
        out["right"] = (final_act & 8) != 0;
        out["fire"] = (final_act & 16) != 0;
        prev_fire = out["fire"].get<bool>();

        if ((tick - last_thought_tick >= 5) && mode_thought != last_thought) {
            out["thought"] = mode_thought;
            last_thought = mode_thought;
            last_thought_tick = tick;
        }
        if (has_team && tick - last_say_tick >= 5) {
            if (tick == 0) {
                out["say"] = "ready";
                last_say_tick = tick;
            } else if (best_enemy_idx >= 0 && tick % 25 == 0) {
                out["say"] = "attack " + std::to_string(tanks[best_enemy_idx].value("id", 0));
                last_say_tick = tick;
            }
        }

        std::cout << out.dump() << '\n' << std::flush;
    }

    return 0;
}
