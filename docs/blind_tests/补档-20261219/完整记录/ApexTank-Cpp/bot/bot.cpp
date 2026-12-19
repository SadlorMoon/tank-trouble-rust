#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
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
    return std::fmod(target - current + 540.0, 360.0) - 180.0;
}

inline double deg2rad(double d) { return d * PI / 180.0; }

inline int jint(const json& j, const char* k, int def = 0) {
    auto it = j.find(k);
    if (it != j.end() && it->is_number()) return it->get<int>();
    return def;
}
inline double jdbl(const json& j, const char* k, double def = 0.0) {
    auto it = j.find(k);
    if (it != j.end() && it->is_number()) return it->get<double>();
    return def;
}
inline bool jbool(const json& j, const char* k, bool def = false) {
    auto it = j.find(k);
    if (it != j.end() && it->is_boolean()) return it->get<bool>();
    return def;
}
inline std::string jstr(const json& j, const char* k, const std::string& def = "") {
    auto it = j.find(k);
    if (it != j.end() && it->is_string()) return it->get<std::string>();
    return def;
}

bool find_json_number(const std::string& s, const char* key, double& out) {
    size_t pos = s.find(key);
    if (pos == std::string::npos) return false;
    pos += std::strlen(key);
    while (pos < s.size() && (s[pos] == ' ' || s[pos] == ':')) ++pos;
    if (pos >= s.size() || s[pos] == 'n') return false;
    char* endp = nullptr;
    out = std::strtod(s.c_str() + pos, &endp);
    return endp != s.c_str() + pos;
}

struct TraceHit {
    bool ok = false;
    bool has_hit_tank = false;
    int hit_tank = -1;
    bool hit_shield = false;
    bool expired = false;
    int ticks = 0;
    int bounces = 0;
};

TraceHit fast_parse_trace_hit(const std::string& s) {
    TraceHit r;
    r.ok = (s.find("\"ok\":true") != std::string::npos);
    if (!r.ok) return r;
    double v = 0;
    if (find_json_number(s, "\"hit_tank\"", v)) {
        r.has_hit_tank = true;
        r.hit_tank = static_cast<int>(std::llround(v));
    }
    r.hit_shield = (s.find("\"hit_shield\":true") != std::string::npos);
    r.expired = (s.find("\"expired\":true") != std::string::npos);
    if (find_json_number(s, "\"ticks\"", v)) r.ticks = static_cast<int>(std::llround(v));
    if (find_json_number(s, "\"bounces\"", v)) r.bounces = static_cast<int>(std::llround(v));
    return r;
}

struct ProbeEntry {
    bool hit = false;
    int hit_tick = 9999;
    int hit_by = -1;
};

void fast_parse_probe(const std::string& s, std::vector<ProbeEntry>& out) {
    out.clear();
    size_t pos = s.find("\"results\":[");
    if (pos == std::string::npos) return;
    pos += 11;
    while (pos < s.size()) {
        size_t obj = s.find('{', pos);
        if (obj == std::string::npos) break;
        size_t end_obj = s.find("\"hits\"", obj);
        if (end_obj == std::string::npos) end_obj = s.find('}', obj);
        if (end_obj == std::string::npos) break;
        ProbeEntry e;
        size_t ht_pos = s.find("\"hit_tick\":", obj);
        if (ht_pos != std::string::npos && ht_pos < end_obj) {
            ht_pos += 11;
            while (ht_pos < end_obj && s[ht_pos] == ' ') ++ht_pos;
            if (ht_pos < end_obj && s[ht_pos] != 'n') {
                e.hit = true;
                e.hit_tick = static_cast<int>(std::strtol(s.c_str() + ht_pos, nullptr, 10));
            }
        }
        size_t hb_pos = s.find("\"hit_by\":", obj);
        if (hb_pos != std::string::npos && hb_pos < end_obj) {
            hb_pos += 9;
            while (hb_pos < end_obj && s[hb_pos] == ' ') ++hb_pos;
            if (hb_pos < end_obj && s[hb_pos] != 'n') {
                e.hit_by = static_cast<int>(std::strtol(s.c_str() + hb_pos, nullptr, 10));
            }
        }
        out.push_back(e);
        size_t close_hits = s.find(']', end_obj);
        if (close_hits == std::string::npos) break;
        size_t close_obj = s.find('}', close_hits);
        if (close_obj == std::string::npos) break;
        pos = close_obj + 1;
    }
}

struct WallRect {
    double x0, y0, x1, y1;
};

struct MazeGrid {
    int w = 1;
    int h = 1;
    double scale = 64.0;
    double wall_thickness = 8.0;
    double half_wall = 4.0;
    std::vector<uint8_t> blocked;
    std::vector<WallRect> wall_rects;

    void build(const json& maze_json) {
        w = maze_json.value("width", 1);
        h = maze_json.value("height", 1);
        scale = maze_json.value("scale", 64.0);
        wall_thickness = 2.0 * std::floor(scale / 16.0);
        half_wall = wall_thickness * 0.5;
        blocked.assign(w * h, 0);
        wall_rects.clear();

        for (int x = 0; x < w; ++x) {
            blocked[0 * w + x] |= 1;
            blocked[(h - 1) * w + x] |= 4;
        }
        for (int y = 0; y < h; ++y) {
            blocked[y * w + 0] |= 8;
            blocked[y * w + (w - 1)] |= 2;
        }
        double max_x = std::floor(w * scale);
        double max_y = std::floor(h * scale);
        wall_rects.push_back({-half_wall, -half_wall, max_x + half_wall, half_wall});
        wall_rects.push_back({-half_wall, max_y - half_wall, max_x + half_wall, max_y + half_wall});
        wall_rects.push_back({-half_wall, -half_wall, half_wall, max_y + half_wall});
        wall_rects.push_back({max_x - half_wall, -half_wall, max_x + half_wall, max_y + half_wall});

        if (maze_json.contains("walls") && maze_json["walls"].is_array()) {
            for (const auto& seg : maze_json["walls"]) {
                if (!seg.is_array() || seg.size() < 4) continue;
                int gx1 = static_cast<int>(std::llround(seg[0].get<double>() / scale));
                int gy1 = static_cast<int>(std::llround(seg[1].get<double>() / scale));
                int gx2 = static_cast<int>(std::llround(seg[2].get<double>() / scale));
                int gy2 = static_cast<int>(std::llround(seg[3].get<double>() / scale));
                if (gy1 == gy2) {
                    int y = gy1;
                    int xa = std::max(0, std::min(gx1, gx2));
                    int xb = std::min(w, std::max(gx1, gx2));
                    for (int x = xa; x < xb; ++x) {
                        if (y > 0 && y <= h) blocked[(y - 1) * w + x] |= 4;
                        if (y >= 0 && y < h) blocked[y * w + x] |= 1;
                    }
                    if (y > 0 && y < h && xb > xa) {
                        double wx1 = std::floor(xa * scale);
                        double wx2 = std::floor(xb * scale);
                        double wy = std::floor(y * scale);
                        wall_rects.push_back({wx1 - half_wall, wy - half_wall, wx2 + half_wall, wy + half_wall});
                    }
                } else if (gx1 == gx2) {
                    int x = gx1;
                    int ya = std::max(0, std::min(gy1, gy2));
                    int yb = std::min(h, std::max(gy1, gy2));
                    for (int y = ya; y < yb; ++y) {
                        if (x > 0 && x <= w) blocked[y * w + (x - 1)] |= 2;
                        if (x >= 0 && x < w) blocked[y * w + x] |= 8;
                    }
                    if (x > 0 && x < w && yb > ya) {
                        double wx = std::floor(x * scale);
                        double wy1 = std::floor(ya * scale);
                        double wy2 = std::floor(yb * scale);
                        wall_rects.push_back({wx - half_wall, wy1 - half_wall, wx + half_wall, wy2 + half_wall});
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

    int next_step(int src_cell, int dst_cell, const std::vector<int>& parent) const {
        if (src_cell == dst_cell || dst_cell < 0 || dst_cell >= w * h) return src_cell;
        if (parent[dst_cell] == -1) return src_cell;
        int cur = dst_cell;
        while (parent[cur] != -1 && parent[cur] != src_cell) {
            cur = parent[cur];
        }
        return cur;
    }

    bool segment_clear(double x1, double y1, double x2, double y2, double pad = 0.0) const {
        double dx = x2 - x1;
        double dy = y2 - y1;
        for (const auto& r : wall_rects) {
            double rx0 = r.x0 - pad, ry0 = r.y0 - pad;
            double rx1 = r.x1 + pad, ry1 = r.y1 + pad;
            double tmin = 0.0, tmax = 1.0;
            if (std::fabs(dx) < 1e-9) {
                if (x1 < rx0 || x1 > rx1) continue;
            } else {
                double t1 = (rx0 - x1) / dx;
                double t2 = (rx1 - x1) / dx;
                if (t1 > t2) std::swap(t1, t2);
                tmin = std::max(tmin, t1);
                tmax = std::min(tmax, t2);
                if (tmin > tmax) continue;
            }
            if (std::fabs(dy) < 1e-9) {
                if (y1 < ry0 || y1 > ry1) continue;
            } else {
                double t1 = (ry0 - y1) / dy;
                double t2 = (ry1 - y1) / dy;
                if (t1 > t2) std::swap(t1, t2);
                tmin = std::max(tmin, t1);
                tmax = std::min(tmax, t2);
                if (tmin > tmax) continue;
            }
            return false;
        }
        return true;
    }

    double ray_wall_dist(double ox, double oy, double dx, double dy, double max_len) const {
        double best_t = max_len;
        for (const auto& r : wall_rects) {
            double tmin = 0.0, tmax = best_t;
            if (std::fabs(dx) < 1e-9) {
                if (ox < r.x0 || ox > r.x1) continue;
            } else {
                double t1 = (r.x0 - ox) / dx;
                double t2 = (r.x1 - ox) / dx;
                if (t1 > t2) std::swap(t1, t2);
                tmin = std::max(tmin, t1);
                tmax = std::min(tmax, t2);
                if (tmin > tmax) continue;
            }
            if (std::fabs(dy) < 1e-9) {
                if (oy < r.y0 || oy > r.y1) continue;
            } else {
                double t1 = (r.y0 - oy) / dy;
                double t2 = (r.y1 - oy) / dy;
                if (t1 > t2) std::swap(t1, t2);
                tmin = std::max(tmin, t1);
                tmax = std::min(tmax, t2);
                if (tmin > tmax) continue;
            }
            if (tmin > 1e-4 && tmin < best_t) best_t = tmin;
        }
        return best_t;
    }

    std::vector<std::array<double, 2>> raycast_reflect(double ox, double oy, double dx, double dy, double max_len) const {
        std::vector<std::array<double, 2>> pts;
        pts.push_back({ox, oy});
        double len_left = max_len;
        double cx = ox, cy = oy;
        double vx = dx, vy = dy;
        double mag = std::hypot(vx, vy);
        if (mag < 1e-9) return pts;
        vx /= mag;
        vy /= mag;

        for (int bounce = 0; bounce < 14 && len_left > 1e-3; ++bounce) {
            double best_t = len_left;
            int hit_axis = 0;
            for (const auto& r : wall_rects) {
                double tmin = 0.0, tmax = best_t;
                int enter_axis = 0;
                if (std::fabs(vx) < 1e-9) {
                    if (cx < r.x0 || cx > r.x1) continue;
                } else {
                    double t1 = (r.x0 - cx) / vx;
                    double t2 = (r.x1 - cx) / vx;
                    if (t1 > t2) std::swap(t1, t2);
                    if (t1 > tmin) { tmin = t1; enter_axis = 1; }
                    tmax = std::min(tmax, t2);
                    if (tmin > tmax) continue;
                }
                if (std::fabs(vy) < 1e-9) {
                    if (cy < r.y0 || cy > r.y1) continue;
                } else {
                    double t1 = (r.y0 - cy) / vy;
                    double t2 = (r.y1 - cy) / vy;
                    if (t1 > t2) std::swap(t1, t2);
                    if (t1 > tmin) { tmin = t1; enter_axis = 2; }
                    tmax = std::min(tmax, t2);
                    if (tmin > tmax) continue;
                }
                if (tmin > 1e-4 && tmin < best_t) {
                    best_t = tmin;
                    hit_axis = enter_axis;
                }
            }
            cx += vx * best_t;
            cy += vy * best_t;
            pts.push_back({cx, cy});
            len_left -= best_t;
            if (hit_axis == 0) break;
            if (hit_axis == 1) { vx = -vx; cx += vx * 0.05; }
            else { vy = -vy; cy += vy * 0.05; }
        }
        return pts;
    }
};

double dist_point_to_seg(double px, double py, double ax, double ay, double bx, double by) {
    double vx = bx - ax, vy = by - ay;
    double wx = px - ax, wy = py - ay;
    double len2 = vx * vx + vy * vy;
    double t = (len2 > 1e-9) ? std::clamp((wx * vx + wy * vy) / len2, 0.0, 1.0) : 0.0;
    return std::hypot(px - (ax + t * vx), py - (ay + t * vy));
}

struct KnownMine {
    double x = 0.0;
    double y = 0.0;
    double trigger_radius = 6.25;
    int owner = -1;
    int created_tick = 0;
};

struct TankInfo {
    int id = -1;
    bool alive = false;
    bool ally = false;
    double x = 0.0, y = 0.0;
    double angle = 0.0;
    std::string weapon = "bullet";
    bool has_shield = false;
    int shield_impacts_left = 0;
    bool has_el_toro = false;
    std::string el_toro_phase;
    int maze_dist = 999;
    double euclid_dist = 1e9;
    double vx = 0.0, vy = 0.0;
};

struct TankMemory {
    double prev_x = 0.0, prev_y = 0.0;
    double vx = 0.0, vy = 0.0;
    bool valid = false;
};

} // namespace

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    tank_sim::SimClient sim;
    sim.rules();

    MazeGrid maze;
    int last_round = -1;
    bool warmed_up = false;
    int last_thought_tick = -100;
    std::string last_thought;
    int last_say_tick = -100;
    int ticks_since_bullet_fire = 100;

    std::vector<KnownMine> known_mines;
    std::array<TankMemory, 16> tank_mem;
    std::vector<ProbeEntry> probe_results;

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
            last_thought_tick = -100;
            last_thought.clear();
            last_say_tick = -100;
            ticks_since_bullet_fire = 100;
            known_mines.clear();
            for (auto& m : tank_mem) m = TankMemory{};
        }

        const int my_id = obs.value("my_id", 0);
        const auto& tanks_json = obs["tanks"];
        const int num_tanks = static_cast<int>(tanks_json.size());
        int my_idx = -1;
        json me = json::object();
        for (int i = 0; i < num_tanks; ++i) {
            int tid = tanks_json[i].value("id", -1);
            if (tid == my_id) {
                my_idx = i;
                me = tanks_json[i];
            }
            if (tanks_json[i].value("alive", false) && tid >= 0 && tid < 16) {
                double tx = tanks_json[i].value("x", 0.0);
                double ty = tanks_json[i].value("y", 0.0);
                if (tank_mem[tid].valid) {
                    tank_mem[tid].vx = 0.6 * (tx - tank_mem[tid].prev_x) + 0.4 * tank_mem[tid].vx;
                    tank_mem[tid].vy = 0.6 * (ty - tank_mem[tid].prev_y) + 0.4 * tank_mem[tid].vy;
                }
                tank_mem[tid].prev_x = tx;
                tank_mem[tid].prev_y = ty;
                tank_mem[tid].valid = true;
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
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        const double scale = maze.scale;
        const double unit = scale / 50.0;

        // Track mines (visible -> persistent memory until detonated)
        if (obs.contains("mines") && obs["mines"].is_array()) {
            for (const auto& m : obs["mines"]) {
                double mx_pos = m.value("x", 0.0);
                double my_pos = m.value("y", 0.0);
                double tr = m.value("trigger_radius", 6.25 * unit);
                int owner = m.value("owner", -1);
                bool found = false;
                for (auto& km : known_mines) {
                    if (std::hypot(km.x - mx_pos, km.y - my_pos) < 0.35 * scale) {
                        km.x = mx_pos; km.y = my_pos; km.trigger_radius = tr;
                        found = true; break;
                    }
                }
                if (!found) known_mines.push_back({mx_pos, my_pos, tr, owner, tick});
            }
        }
        if (obs.contains("events") && obs["events"].is_array()) {
            for (const auto& ev : obs["events"]) {
                if (ev.value("kind", "") == "detonated" && ev.value("weapon", "") == "mine") {
                    double ex = ev.value("x", 0.0), ey = ev.value("y", 0.0);
                    known_mines.erase(
                        std::remove_if(known_mines.begin(), known_mines.end(),
                            [&](const KnownMine& km) { return std::hypot(km.x - ex, km.y - ey) < 0.55 * scale; }),
                        known_mines.end());
                }
            }
        }
        if (obs.contains("projectiles") && obs["projectiles"].is_array()) {
            for (const auto& p : obs["projectiles"]) {
                if (p.value("kind", "") == "fragment") {
                    double px = p.value("x", 0.0), py = p.value("y", 0.0);
                    known_mines.erase(
                        std::remove_if(known_mines.begin(), known_mines.end(),
                            [&](const KnownMine& km) { return (tick - km.created_tick > 25) && std::hypot(km.x - px, km.y - py) < 0.35 * scale; }),
                        known_mines.end());
                }
            }
        }

        // Parse teammate messages
        int teammate_target_id = -1;
        if (obs.contains("team_msgs") && obs["team_msgs"].is_array()) {
            for (const auto& msg : obs["team_msgs"]) {
                std::string txt = msg.value("text", "");
                if (txt.rfind("MINE:", 0) == 0) {
                    double mxp = 0, myp = 0;
                    if (std::sscanf(txt.c_str() + 5, "%lf,%lf", &mxp, &myp) == 2) {
                        bool found = false;
                        for (const auto& km : known_mines) {
                            if (std::hypot(km.x - mxp, km.y - myp) < 0.35 * scale) { found = true; break; }
                        }
                        if (!found) known_mines.push_back({mxp, myp, 6.25 * unit, msg.value("from", -1), tick});
                    }
                } else if (txt.rfind("TGT:", 0) == 0) {
                    teammate_target_id = std::atoi(txt.c_str() + 4);
                }
            }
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

        const double mx = me.value("x", 0.0);
        const double my = me.value("y", 0.0);
        const double angle_deg = me.value("angle", 0.0);
        const std::string weapon = me.value("weapon", "bullet");
        const std::string phase = obs.value("phase", "playing");
        const bool trigger_latched = me.value("trigger_latched", false);
        const bool control_locked = me.value("control_locked", false);
        const int live_bullets = me.value("live_bullets", 0);
        const int max_bullets = me.value("max_bullets", 5);
        std::string equip_kind = "";
        if (me.contains("equipment") && me["equipment"].is_object()) {
            equip_kind = me["equipment"].value("kind", "");
        }

        ticks_since_bullet_fire++;

        int my_cell = maze.cell_of(mx, my);
        std::vector<int> dist, parent;
        maze.bfs(my_cell, dist, parent);

        std::vector<TankInfo> all_tanks(num_tanks);
        int alive_enemies = 0;
        int nearby_enemies = 0;
        for (int i = 0; i < num_tanks; ++i) {
            TankInfo& ti = all_tanks[i];
            ti.id = tanks_json[i].value("id", -1);
            ti.alive = tanks_json[i].value("alive", false);
            ti.ally = (ti.id == my_id) || (has_team && tanks_json[i].contains("team") && !tanks_json[i]["team"].is_null() && tanks_json[i]["team"].get<int>() == my_team);
            ti.x = tanks_json[i].value("x", 0.0);
            ti.y = tanks_json[i].value("y", 0.0);
            ti.angle = tanks_json[i].value("angle", 0.0);
            ti.weapon = tanks_json[i].value("weapon", "bullet");
            if (tanks_json[i].contains("equipment") && tanks_json[i]["equipment"].is_object()) {
                const auto& eq = tanks_json[i]["equipment"];
                std::string ek = eq.value("kind", "");
                if (ek == "shield") {
                    ti.has_shield = true;
                    ti.shield_impacts_left = eq.value("impacts_left", 0);
                } else if (ek == "el_toro") {
                    ti.has_el_toro = true;
                    ti.el_toro_phase = eq.value("phase", "");
                }
            }
            if (ti.id >= 0 && ti.id < 16 && tank_mem[ti.id].valid) {
                ti.vx = tank_mem[ti.id].vx;
                ti.vy = tank_mem[ti.id].vy;
            }
            int ec = maze.cell_of(ti.x, ti.y);
            ti.maze_dist = (ec >= 0 && ec < (int)dist.size() && dist[ec] >= 0) ? dist[ec] : 999;
            ti.euclid_dist = std::hypot(ti.x - mx, ti.y - my);
            if (ti.alive && !ti.ally) {
                alive_enemies++;
                if (ti.maze_dist <= 2) nearby_enemies++;
            }
        }

        auto is_ally_id = [&](int tid) -> bool {
            for (const auto& ti : all_tanks) if (ti.id == tid) return ti.ally;
            return false;
        };

        // Remote Missile active steering (tank is locked)
        if (control_locked && me.contains("my_rc_missile") && me["my_rc_missile"].is_object()) {
            const auto& rc = me["my_rc_missile"];
            double rmx = rc.value("x", mx);
            double rmy = rc.value("y", my);
            double rm_ang = rc.value("angle", 0.0);
            double rm_vx = rc.value("vx", 0.0);
            double rm_vy = rc.value("vy", 0.0);
            double vel_ang = (std::hypot(rm_vx, rm_vy) > 0.1) ? norm_deg(std::atan2(rm_vx, -rm_vy) * 180.0 / PI) : rm_ang;
            double eff_ang = norm_deg(rm_ang + 0.35 * angle_diff(vel_ang, rm_ang));

            int rc_cell = maze.cell_of(rmx, rmy);
            std::vector<int> rdist, rparent;
            maze.bfs(rc_cell, rdist, rparent);

            int best_e = -1;
            int best_md = 1e9;
            double best_ed = 1e18;
            for (int i = 0; i < num_tanks; ++i) {
                if (!all_tanks[i].alive || all_tanks[i].ally) continue;
                int ec = maze.cell_of(all_tanks[i].x, all_tanks[i].y);
                int md = (ec >= 0 && ec < (int)rdist.size() && rdist[ec] >= 0) ? rdist[ec] : 999;
                double ed = std::hypot(all_tanks[i].x - rmx, all_tanks[i].y - rmy);
                if (md < best_md || (md == best_md && ed < best_ed)) {
                    best_md = md; best_ed = ed; best_e = i;
                }
            }

            if (best_e >= 0) {
                double ex = all_tanks[best_e].x, ey = all_tanks[best_e].y;
                double tx = ex, ty = ey;
                int ec = maze.cell_of(ex, ey);
                if (!maze.segment_clear(rmx, rmy, ex, ey, 0.12 * scale)) {
                    int n1 = maze.next_step(rc_cell, ec, rparent);
                    int n2 = maze.next_step(n1, ec, rparent);
                    double x1 = (n1 % maze.w + 0.5) * scale;
                    double y1 = (n1 / maze.w + 0.5) * scale;
                    double x2 = (n2 % maze.w + 0.5) * scale;
                    double y2 = (n2 / maze.w + 0.5) * scale;
                    tx = 0.65 * x1 + 0.35 * x2;
                    ty = 0.65 * y1 + 0.35 * y2;
                }
                for (const auto& ti : all_tanks) {
                    if (!ti.alive || !ti.ally) continue;
                    double d_ally = std::hypot(ti.x - rmx, ti.y - rmy);
                    if (d_ally < 0.78 * scale) {
                        double seg_d = dist_point_to_seg(ti.x, ti.y, rmx, rmy, tx, ty);
                        if (seg_d < 0.48 * scale) {
                            double away_x = rmx - ti.x, away_y = rmy - ti.y;
                            double am = std::hypot(away_x, away_y);
                            if (am > 1e-3) {
                                tx = rmx + (away_x / am) * scale;
                                ty = rmy + (away_y / am) * scale;
                            }
                        }
                    }
                }
                double goal_deg = norm_deg(std::atan2(tx - rmx, -(ty - rmy)) * 180.0 / PI);
                double diff = angle_diff(goal_deg, eff_ang);
                out["left"] = diff < -6.0;
                out["right"] = diff > 6.0;
            }
            if (tick - last_thought_tick >= 5 && last_thought != "控导弹") {
                out["thought"] = "控导弹";
                last_thought = "控导弹";
                last_thought_tick = tick;
            }
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        // Count active hazards on map to skip sim_probe when field is completely quiet
        int num_bullets = obs.contains("bullets") ? (int)obs["bullets"].size() : 0;
        int num_proj = obs.contains("projectiles") ? (int)obs["projectiles"].size() : 0;
        int num_lasers = obs.contains("lasers") ? (int)obs["lasers"].size() : 0;
        int num_dr = obs.contains("death_rays") ? (int)obs["death_rays"].size() : 0;
        int num_mines_vis = obs.contains("mines") ? (int)obs["mines"].size() : 0;
        int num_aimers = obs.contains("aimers") ? (int)obs["aimers"].size() : 0;
        int total_hazards = num_bullets + num_proj + num_lasers + num_dr + num_mines_vis + num_aimers;

        // Detect active homing missile chasing us!
        bool homing_chasing_me = false;
        double homing_x = 0.0, homing_y = 0.0;
        if (obs.contains("projectiles") && obs["projectiles"].is_array()) {
            for (const auto& p : obs["projectiles"]) {
                if (jstr(p, "kind") == "homing") {
                    bool locked = jbool(p, "locked", false);
                    int target = jint(p, "target", -1);
                    if ((locked && target == my_id) || (!locked && jint(p, "owner", -1) == my_id && jint(p, "ticks_left", 250) < 215)) {
                        double hx = jdbl(p, "x", 0.0), hy = jdbl(p, "y", 0.0);
                        if (std::hypot(hx - mx, hy - my) < 3.5 * scale) {
                            homing_chasing_me = true;
                            homing_x = hx;
                            homing_y = hy;
                            break;
                        }
                    }
                }
            }
        }

        // Choose primary enemy target
        int best_enemy_idx = -1;
        double best_target_score = 1e18;
        int best_enemy_md = 999;
        for (int i = 0; i < num_tanks; ++i) {
            if (!all_tanks[i].alive || all_tanks[i].ally) continue;
            double sc = all_tanks[i].maze_dist * 100.0 + all_tanks[i].euclid_dist / scale;
            if (has_team && all_tanks[i].id == teammate_target_id && num_tanks >= 4) {
                sc += 150.0;
            }
            if (sc < best_target_score) {
                best_target_score = sc;
                best_enemy_idx = i;
                best_enemy_md = all_tanks[i].maze_dist;
            }
        }

        int goal_cell = my_cell;
        double goal_wx = mx, goal_wy = my;
        std::string mode_thought = (phase == "aftermath") ? "残局稳" : "接敌";

        if (best_enemy_idx >= 0) {
            goal_wx = all_tanks[best_enemy_idx].x;
            goal_wy = all_tanks[best_enemy_idx].y;
            goal_cell = maze.cell_of(goal_wx, goal_wy);
        }

        // Homing kiting overrides crate/chase when chased!
        if (phase == "playing" && homing_chasing_me) {
            // Pick adjacent open maze cell farthest from homing missile (breaking LOS!)
            int hcell = maze.cell_of(homing_x, homing_y);
            std::vector<int> hdist, hparent;
            maze.bfs(hcell, hdist, hparent);
            static constexpr int dx[4] = {0, 1, 0, -1};
            static constexpr int dy[4] = {-1, 0, 1, 0};
            int ux = my_cell % maze.w, uy = my_cell / maze.w;
            int best_escape_cell = my_cell;
            int best_hd = (my_cell >= 0 && my_cell < (int)hdist.size()) ? hdist[my_cell] : 0;
            for (int d = 0; d < 4; ++d) {
                if (maze.blocked[my_cell] & (1 << d)) continue;
                int vx = ux + dx[d], vy = uy + dy[d];
                if (vx < 0 || vx >= maze.w || vy < 0 || vy >= maze.h) continue;
                int vc = vy * maze.w + vx;
                if (hdist[vc] > best_hd) {
                    best_hd = hdist[vc];
                    best_escape_cell = vc;
                }
            }
            goal_cell = best_escape_cell;
            goal_wx = (goal_cell % maze.w + 0.5) * scale;
            goal_wy = (goal_cell / maze.w + 0.5) * scale;
            mode_thought = "诱追踪";
        } else if (phase == "playing" && obs.contains("crates") && obs["crates"].is_array()) {
            double best_crate_score = 1e18;
            for (const auto& c : obs["crates"]) {
                bool is_equip = !c["equip"].is_null();
                bool is_weapon = !c["weapon"].is_null();
                if (is_weapon && weapon != "bullet") continue;
                if (is_equip && !equip_kind.empty()) continue;
                double cx = c.value("x", 0.0), cy = c.value("y", 0.0);
                int cc = maze.cell_of(cx, cy);
                int cd = (cc >= 0 && cc < (int)dist.size() && dist[cc] >= 0) ? dist[cc] : 999;
                if (cd > 7) continue;
                double sc = cd + std::hypot(cx - mx, cy - my) / (scale * 10.0);
                if (sc < best_crate_score) {
                    best_crate_score = sc;
                    goal_cell = cc;
                    goal_wx = cx;
                    goal_wy = cy;
                    mode_thought = "夺箱";
                }
            }
        }

        // Check ally proximity before firing ANY weapon
        bool ally_in_front_close = false;
        for (const auto& ti : all_tanks) {
            if (!ti.alive || !ti.ally || ti.id == my_id) continue;
            double d = std::hypot(ti.x - mx, ti.y - my);
            double adeg = norm_deg(std::atan2(ti.x - mx, -(ti.y - my)) * 180.0 / PI);
            if (d < 0.78 * scale && std::fabs(angle_diff(adeg, angle_deg)) < 40.0) {
                ally_in_front_close = true;
                break;
            }
        }

        bool want_fire = false;

        // Frag manual detonation check
        if (weapon == "frag" && me.contains("my_frag") && me["my_frag"].is_object()) {
            const auto& fr = me["my_frag"];
            double fx = fr.value("x", 0.0), fy = fr.value("y", 0.0);
            if (fr.value("can_detonate", false) && !trigger_latched) {
                double dist_self = std::hypot(fx - mx, fy - my);
                bool self_wall_safe = !maze.segment_clear(fx, fy, mx, my, 0.04 * scale);
                bool self_safe = self_wall_safe || dist_self > 2.25 * scale;
                bool ally_safe = true;
                bool enemy_in_blast = false;
                for (const auto& ti : all_tanks) {
                    if (!ti.alive) continue;
                    double d = std::hypot(fx - ti.x, fy - ti.y);
                    bool los = maze.segment_clear(fx, fy, ti.x, ti.y, 0.02 * scale);
                    if (ti.ally) {
                        if (ti.id != my_id && los && d < 1.95 * scale) ally_safe = false;
                    } else {
                        if (los && d < 1.35 * scale) enemy_in_blast = true;
                    }
                }
                if (self_safe && ally_safe && enemy_in_blast) {
                    want_fire = true;
                    mode_thought = "引爆";
                }
            }
        }

        double aim_override_deg = -1.0;
        bool has_aim_override = false;

        auto safe_to_lock = [&](int lock_ticks) -> bool {
            if (total_hazards == 0) return true;
            int lt = (num_tanks <= 4) ? lock_ticks : std::min(lock_ticks, 12);
            std::vector<uint8_t> lock_plan(lt * num_tanks, 0);
            std::vector<ProbeEntry> lp;
            fast_parse_probe(sim.probe_raw(lock_plan, num_tanks, lt, my_id), lp);
            return lp.empty() || !lp[0].hit;
        };

        if (phase == "playing" && !control_locked && !ally_in_front_close) {
            double rad = deg2rad(angle_deg);
            double muzzle = 0.28125 * scale;
            double bspeed = 4.5 * unit;
            double bx = mx + std::sin(rad) * muzzle;
            double by = my - std::cos(rad) * muzzle;
            double vx = std::sin(rad) * bspeed;
            double vy = -std::cos(rad) * bspeed;

            if (weapon == "bullet") {
                if (equip_kind == "el_toro" && me.contains("equipment") && me["equipment"].value("phase", "") == "ready") {
                    if (best_enemy_idx >= 0 && !trigger_latched) {
                        const auto& en = all_tanks[best_enemy_idx];
                        double edeg = norm_deg(std::atan2(en.x - mx, -(en.y - my)) * 180.0 / PI);
                        if (en.euclid_dist < 2.8 * scale && std::fabs(angle_diff(edeg, angle_deg)) < 14.0 &&
                            maze.segment_clear(mx, my, en.x, en.y, 0.16 * scale)) {
                            bool ally_in_way = false;
                            for (const auto& ti : all_tanks) {
                                if (!ti.alive || !ti.ally || ti.id == my_id) continue;
                                if (dist_point_to_seg(ti.x, ti.y, mx, my, en.x, en.y) < 0.5 * scale) ally_in_way = true;
                            }
                            if (!ally_in_way && safe_to_lock(14)) {
                                want_fire = true;
                                mode_thought = "蛮牛冲";
                            }
                        }
                    }
                } else {
                    // Direct & controlled bounce shot check (tighter in tiny dense 8-player mazes)
                    if (!trigger_latched && live_bullets < max_bullets) {
                        int max_t = (scale < 42.0) ? ((live_bullets == 0) ? 38 : 26)
                                                   : ((live_bullets == 0) ? 55 : ((live_bullets < 3) ? 38 : 24));
                        auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(bx, by, vx, vy, my_id, max_t, 250));
                        if (tr.ok && tr.has_hit_tank && !is_ally_id(tr.hit_tank)) {
                            int b_cap = (scale < 42.0) ? 30 : 40;
                            bool ok_bounce = (tr.bounces == 0) || (tr.ticks <= b_cap && live_bullets < 2) || (tr.ticks <= 24 && live_bullets < 4);
                            if (ok_bounce && (!tr.hit_shield || (live_bullets < 2 && tr.ticks > 12))) {
                                want_fire = true;
                            }
                        }
                        // Predictive lead shot if enemy is moving with clear LOS!
                        if (!want_fire && best_enemy_idx >= 0 && live_bullets < 3) {
                            const auto& en = all_tanks[best_enemy_idx];
                            if (en.euclid_dist < 3.2 * scale && maze.segment_clear(mx, my, en.x, en.y, 0.04 * scale)) {
                                double t_flight = en.euclid_dist / bspeed;
                                double px = en.x + en.vx * t_flight * 0.75;
                                double py = en.y + en.vy * t_flight * 0.75;
                                double lead_deg = norm_deg(std::atan2(px - mx, -(py - my)) * 180.0 / PI);
                                if (std::fabs(angle_diff(lead_deg, angle_deg)) < 6.0 && maze.segment_clear(bx, by, px, py, 0.02 * scale)) {
                                    auto tr2 = fast_parse_trace_hit(sim.trace_bullet_hit(bx, by, vx, vy, my_id, 32, 250));
                                    if (!tr2.has_hit_tank || !is_ally_id(tr2.hit_tank)) {
                                        want_fire = true;
                                        mode_thought = "预判狙";
                                    }
                                }
                            }
                        }
                    }

                    // Focused fast bank-shot discovery ONLY when blocked by wall & ammo == 0
                    if (!want_fire && live_bullets == 0 && best_enemy_idx >= 0 && best_enemy_md <= 3) {
                        bool has_los = maze.segment_clear(mx, my, all_tanks[best_enemy_idx].x, all_tanks[best_enemy_idx].y, 0.02 * scale);
                        if (!has_los) {
                            static constexpr int FAST_ANGLES[4] = {-15, 15, -30, 30};
                            int best_ticks = 24;
                            for (int off : FAST_ANGLES) {
                                double cand_ang = norm_deg(angle_deg + off);
                                double crad = deg2rad(cand_ang);
                                double cbx = mx + std::sin(crad) * muzzle;
                                double cby = my - std::cos(crad) * muzzle;
                                double cvx = std::sin(crad) * bspeed;
                                double cvy = -std::cos(crad) * bspeed;
                                auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(cbx, cby, cvx, cvy, my_id, 24, 250));
                                if (tr.ok && tr.has_hit_tank && !tr.hit_shield && !is_ally_id(tr.hit_tank) && tr.ticks < best_ticks) {
                                    best_ticks = tr.ticks;
                                    aim_override_deg = cand_ang;
                                    has_aim_override = true;
                                    mode_thought = "反弹狙";
                                }
                            }
                        }
                    }
                }
            } else if (weapon == "laser") {
                auto ray_pts = maze.raycast_reflect(bx, by, std::sin(rad), -std::cos(rad), 560.0 * unit);
                double hit_radius = 0.22 * scale;
                double cum_len = 0.0;
                bool hits_enemy = false, hits_bad = false;
                for (size_t k = 1; k < ray_pts.size(); ++k) {
                    double ax = ray_pts[k - 1][0], ay = ray_pts[k - 1][1];
                    double px = ray_pts[k][0], py = ray_pts[k][1];
                    double seg_len = std::hypot(px - ax, py - ay);
                    if (cum_len + seg_len > 7.0 * unit) {
                        for (const auto& ti : all_tanks) {
                            if (!ti.alive) continue;
                            if (dist_point_to_seg(ti.x, ti.y, ax, ay, px, py) < hit_radius) {
                                if (ti.ally) { hits_bad = true; break; }
                                else hits_enemy = true;
                            }
                        }
                    }
                    if (hits_bad || hits_enemy) break;
                    cum_len += seg_len;
                }
                if (hits_enemy && !hits_bad && !trigger_latched) {
                    want_fire = true;
                    mode_thought = "蓄激光";
                }
            } else if (weapon == "frag" && (!me.contains("my_frag") || me["my_frag"].is_null())) {
                if (!trigger_latched && best_enemy_idx >= 0) {
                    double ed = all_tanks[best_enemy_idx].euclid_dist;
                    double wall_d = maze.ray_wall_dist(bx, by, std::sin(rad), -std::cos(rad), 2.5 * scale);
                    if (ed > 1.45 * scale && wall_d > 0.9 * scale) {
                        auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(bx, by, vx, vy, my_id, 60, 250));
                        if (tr.ok && tr.ticks > 18 && (!tr.has_hit_tank || !is_ally_id(tr.hit_tank))) {
                            if (tr.has_hit_tank || (best_enemy_md <= 2 && maze.segment_clear(mx, my, all_tanks[best_enemy_idx].x, all_tanks[best_enemy_idx].y, 0.05 * scale))) {
                                want_fire = true;
                            }
                        }
                    }
                }
            } else if (weapon == "gatling") {
                bool gat_active = me.contains("gatling") && me["gatling"].value("active", false);
                int shots_left = me.contains("gatling") ? me["gatling"].value("shots_left", 0) : 0;
                double wall_d = maze.ray_wall_dist(bx, by, std::sin(rad), -std::cos(rad), 2.5 * scale);
                auto gat_ray_safe = [&](double ang_off) -> bool {
                    double r2 = deg2rad(angle_deg + ang_off);
                    double gx = mx + std::sin(r2) * muzzle;
                    double gy = my - std::cos(r2) * muzzle;
                    auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(gx, gy, std::sin(r2) * 5.5 * unit, -std::cos(r2) * 5.5 * unit, my_id, 32, 125));
                    return tr.ok && (!tr.has_hit_tank || !is_ally_id(tr.hit_tank));
                };
                if (gat_active) {
                    if (shots_left > 0 && wall_d > 0.85 * scale && gat_ray_safe(0.0) && gat_ray_safe(-6.0) && gat_ray_safe(6.0)) {
                        want_fire = true;
                        mode_thought = "加特林";
                    }
                } else if (!trigger_latched && best_enemy_idx >= 0 && wall_d > 1.2 * scale) {
                    const auto& en = all_tanks[best_enemy_idx];
                    double edeg = norm_deg(std::atan2(en.x - mx, -(en.y - my)) * 180.0 / PI);
                    if (best_enemy_md <= 3 && std::fabs(angle_diff(edeg, angle_deg)) < 16.0 &&
                        maze.segment_clear(mx, my, en.x, en.y, 0.05 * scale)) {
                        if (gat_ray_safe(0.0) && gat_ray_safe(-6.5) && gat_ray_safe(6.5)) {
                            want_fire = true;
                            mode_thought = "加特林";
                        }
                    }
                }
            } else if (weapon == "homing") {
                if (!trigger_latched && best_enemy_idx >= 0 && best_enemy_md <= 3) {
                    auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(bx, by, vx, vy, my_id, 48, 250));
                    bool direct_enemy_hit = tr.ok && tr.has_hit_tank && !is_ally_id(tr.hit_tank);
                    double wall_d = maze.ray_wall_dist(bx, by, std::sin(rad), -std::cos(rad), 2.0 * scale);
                    if (direct_enemy_hit) {
                        want_fire = true;
                    } else if (wall_d > 0.85 * scale && tr.ok && tr.ticks > 18 && (!tr.has_hit_tank || !is_ally_id(tr.hit_tank)) &&
                               all_tanks[best_enemy_idx].euclid_dist > 0.75 * scale) {
                        want_fire = true;
                    }
                }
            } else if (weapon == "remote") {
                if (!trigger_latched && best_enemy_idx >= 0) {
                    bool exposed = false;
                    for (const auto& ti : all_tanks) {
                        if (!ti.alive || ti.ally) continue;
                        bool dangerous_gun = (ti.weapon == "bullet" || ti.weapon == "gatling" || ti.weapon == "laser");
                        if (dangerous_gun && ((ti.euclid_dist < 2.4 * scale && maze.segment_clear(ti.x, ti.y, mx, my, 0.02 * scale)) || ti.maze_dist <= 1)) {
                            exposed = true;
                            break;
                        }
                    }
                    double wall_d = maze.ray_wall_dist(bx, by, std::sin(rad), -std::cos(rad), 2.0 * scale);
                    if (!exposed && wall_d > 0.7 * scale) {
                        auto tr = fast_parse_trace_hit(sim.trace_bullet_hit(bx, by, vx, vy, my_id, 25, 250));
                        int lock_check = (live_bullets > 0) ? 28 : 18;
                        if (tr.ok && (!tr.has_hit_tank || !is_ally_id(tr.hit_tank)) && safe_to_lock(lock_check)) {
                            want_fire = true;
                        }
                    }
                }
            } else if (weapon == "death_ray") {
                if (!trigger_latched && best_enemy_idx >= 0) {
                    bool close_exposed = false;
                    for (const auto& ti : all_tanks) {
                        if (!ti.alive || ti.ally) continue;
                        bool dangerous_gun = (ti.weapon == "bullet" || ti.weapon == "gatling" || ti.weapon == "laser");
                        if (dangerous_gun && ti.euclid_dist < 2.2 * scale && maze.segment_clear(ti.x, ti.y, mx, my, 0.02 * scale)) {
                            close_exposed = true;
                            break;
                        }
                    }
                    const auto& en = all_tanks[best_enemy_idx];
                    double edeg = norm_deg(std::atan2(en.x - mx, -(en.y - my)) * 180.0 / PI);
                    if (!close_exposed) {
                        aim_override_deg = edeg;
                        has_aim_override = true;
                        if (std::fabs(angle_diff(edeg, angle_deg)) < 8.5) {
                            bool ally_in_cone = false;
                            for (const auto& ti : all_tanks) {
                                if (!ti.alive || !ti.ally || ti.id == my_id) continue;
                                double adeg = norm_deg(std::atan2(ti.x - mx, -(ti.y - my)) * 180.0 / PI);
                                if (std::fabs(angle_diff(adeg, angle_deg)) < 16.0) ally_in_cone = true;
                            }
                            if (!ally_in_cone && safe_to_lock(18)) {
                                want_fire = true;
                                mode_thought = "死光斩";
                            }
                        } else {
                            mode_thought = "死光瞄";
                        }
                    }
                }
            } else if (weapon == "mine") {
                if (!trigger_latched && me.value("mines_left", 0) > 0 && tick > 5) {
                    double drop_x = mx - std::sin(rad) * 0.42 * scale;
                    double drop_y = my + std::cos(rad) * 0.42 * scale;
                    bool too_close_mine = false;
                    for (const auto& km : known_mines) {
                        if (std::hypot(km.x - drop_x, km.y - drop_y) < 0.75 * scale) { too_close_mine = true; break; }
                    }
                    if (!too_close_mine && best_enemy_md <= 3) {
                        want_fire = true;
                        mode_thought = "布雷";
                    }
                }
            }
        }

        // Compute navigation waypoint with predictive aiming if LOS
        double target_wx = goal_wx, target_wy = goal_wy;
        if (!homing_chasing_me && best_enemy_idx >= 0 && goal_cell == maze.cell_of(all_tanks[best_enemy_idx].x, all_tanks[best_enemy_idx].y)) {
            const auto& en = all_tanks[best_enemy_idx];
            if (maze.segment_clear(mx, my, en.x, en.y, 0.05 * scale)) {
                double t_est = std::min(15.0, en.euclid_dist / (4.5 * unit));
                target_wx = en.x + en.vx * t_est * 0.65;
                target_wy = en.y + en.vy * t_est * 0.65;
            }
        }
        if (goal_cell != my_cell && (homing_chasing_me || !maze.segment_clear(mx, my, target_wx, target_wy, 0.1 * scale))) {
            int nxt = maze.next_step(my_cell, goal_cell, parent);
            int nxt2 = maze.next_step(nxt, goal_cell, parent);
            double x1 = (nxt % maze.w + 0.5) * scale;
            double y1 = (nxt / maze.w + 0.5) * scale;
            double x2 = (nxt2 % maze.w + 0.5) * scale;
            double y2 = (nxt2 / maze.w + 0.5) * scale;
            target_wx = (nxt2 != nxt) ? (0.75 * x1 + 0.25 * x2) : x1;
            target_wy = (nxt2 != nxt) ? (0.75 * y1 + 0.25 * y2) : y1;
        }

        if (has_team) {
            for (const auto& ti : all_tanks) {
                if (!ti.alive || !ti.ally || ti.id == my_id) continue;
                double d = std::hypot(mx - ti.x, my - ti.y);
                if (d < 0.9 * scale && d > 1e-3) {
                    target_wx += (mx - ti.x) / d * scale * 1.4;
                    target_wy += (my - ti.y) / d * scale * 1.4;
                }
            }
        }

        double goal_deg = norm_deg(std::atan2(target_wx - mx, -(target_wy - my)) * 180.0 / PI);
        if (has_aim_override) {
            goal_deg = aim_override_deg;
        }
        double diff = angle_diff(goal_deg, angle_deg);

        bool go_fwd = (!has_aim_override) && (std::fabs(diff) < 48.0);
        bool go_bwd = false;
        bool go_left = diff < -5.0;
        bool go_right = diff > 5.0;

        if (homing_chasing_me) {
            go_fwd = (std::fabs(diff) < 60.0);
            go_bwd = false;
        }

        // Tactical spacing & close frag retreat
        if (phase == "playing" && best_enemy_idx >= 0 && !has_aim_override && !homing_chasing_me) {
            const auto& en = all_tanks[best_enemy_idx];
            if (weapon == "frag" && (!me.contains("my_frag") || me["my_frag"].is_null()) && en.euclid_dist < 1.45 * scale) {
                go_fwd = false;
                go_bwd = (std::fabs(diff) < 45.0);
            } else if (nearby_enemies >= 2 && en.euclid_dist < 1.8 * scale && equip_kind != "el_toro") {
                go_fwd = false;
                go_bwd = (std::fabs(diff) < 35.0);
            } else if (en.euclid_dist < 1.15 * scale && equip_kind != "el_toro" && weapon != "death_ray" &&
                       maze.segment_clear(en.x, en.y, mx, my, 0.02 * scale)) {
                double to_me = norm_deg(std::atan2(mx - en.x, -(my - en.y)) * 180.0 / PI);
                if (std::fabs(angle_diff(to_me, en.angle)) < 25.0) {
                    // Keep aiming at enemy while backing out of close barrel line!
                    go_fwd = false;
                    go_bwd = (std::fabs(diff) < 35.0);
                }
            }
        }

        if (weapon == "gatling" && me.contains("gatling") && me["gatling"].value("active", false)) {
            go_fwd = false;
        }

        if (phase == "aftermath") {
            go_fwd = false; go_bwd = false; go_left = false; go_right = false; want_fire = false;
        }

        if (weapon == "bullet" && equip_kind != "el_toro" && ticks_since_bullet_fire <= 2) {
            go_fwd = false;
        }

        auto min_mine_dist = [&](double px, double py) -> double {
            double md = 1e9;
            for (const auto& km : known_mines) {
                if (tick - km.created_tick < 18 && km.owner == my_id) continue;
                md = std::min(md, std::hypot(px - km.x, py - km.y));
            }
            return md;
        };

        auto path_min_mine_dist = [&](uint8_t m1) -> double {
            double d_ang = ((m1 & 8) ? 10.0 : 0.0) - ((m1 & 4) ? 10.0 : 0.0);
            double spd = ((m1 & 1) ? 4.0 : 0.0) - ((m1 & 2) ? 2.5 : 0.0);
            double best = 1e9;
            for (int t : {1, 2, 3, 4, 6}) {
                double pr = deg2rad(angle_deg + d_ang * (t * 0.5));
                double tx = mx + std::sin(pr) * spd * unit * t;
                double ty = my - std::cos(pr) * spd * unit * t;
                best = std::min(best, min_mine_dist(tx, ty));
            }
            return best;
        };

        auto score_pos = [&](uint8_t m1, double px, double py) -> double {
            double penalty = 0.0;
            // Multi-point mine avoidance (prevents stepping over a mine between t=0 and t=4)
            double md_now = min_mine_dist(mx, my);
            double md_path = path_min_mine_dist(m1);
            if (md_path < 0.42 * scale) penalty -= 3800.0;
            else if (md_path < 0.54 * scale) penalty -= 1400.0;
            double md_next = min_mine_dist(px, py);
            if (md_now < 0.58 * scale && md_next > md_now) penalty += 700.0;

            // Avoid enemy El Toro charge line!
            for (const auto& ti : all_tanks) {
                if (!ti.alive || ti.ally || !ti.has_el_toro) continue;
                if (ti.euclid_dist < 2.8 * scale && maze.segment_clear(ti.x, ti.y, mx, my, 0.05 * scale)) {
                    double tr = deg2rad(ti.angle);
                    double tx2 = ti.x + std::sin(tr) * 2.6 * scale;
                    double ty2 = ti.y - std::cos(tr) * 2.6 * scale;
                    if (dist_point_to_seg(px, py, ti.x, ti.y, tx2, ty2) < 0.55 * scale) {
                        penalty -= 3200.0;
                    }
                }
            }

            // Avoid driving toward own unexploded frag
            if (weapon == "frag" && me.contains("my_frag") && me["my_frag"].is_object()) {
                double fx = me["my_frag"].value("x", 0.0), fy = me["my_frag"].value("y", 0.0);
                double fd_now = std::hypot(mx - fx, my - fy);
                double fd_next = std::hypot(px - fx, py - fy);
                if (fd_next < 1.9 * scale && fd_next < fd_now) penalty -= 2500.0;
            }

            // Avoid enemy laser aimers
            if (obs.contains("aimers") && obs["aimers"].is_array()) {
                for (const auto& am : obs["aimers"]) {
                    int owner = jint(am, "owner", -1);
                    if (owner == my_id || is_ally_id(owner)) continue;
                    if (am.contains("points") && am["points"].is_array()) {
                        const auto& pts = am["points"];
                        for (size_t k = 1; k < pts.size(); ++k) {
                            if (!pts[k-1].is_array() || !pts[k].is_array() || pts[k-1].size() < 2 || pts[k].size() < 2) continue;
                            double ld = dist_point_to_seg(px, py, pts[k-1][0].get<double>(), pts[k-1][1].get<double>(),
                                                          pts[k][0].get<double>(), pts[k][1].get<double>());
                            if (ld < 0.30 * scale) penalty -= 900.0;
                        }
                    }
                }
            }

            // Avoid enemy charging death rays!
            if (obs.contains("death_rays") && obs["death_rays"].is_array()) {
                for (const auto& dr : obs["death_rays"]) {
                    int owner = jint(dr, "owner", -1);
                    if (owner == my_id || is_ally_id(owner)) continue;
                    if (dr.contains("origin") && dr["origin"].is_array() && dr["origin"].size() >= 2) {
                        double ox = dr["origin"][0].get<double>(), oy = dr["origin"][1].get<double>();
                        double ang = jdbl(dr, "angle", 0.0);
                        double r_dr = deg2rad(ang);
                        double ex = ox + std::sin(r_dr) * 800.0;
                        double ey = oy - std::cos(r_dr) * 800.0;
                        if (dist_point_to_seg(px, py, ox, oy, ex, ey) < 0.45 * scale) penalty -= 4000.0;
                    }
                }
            }

            // Discourage backing straight into wall when moving away from bullets isn't needed
            (void)m1;
            return penalty;
        };

        uint8_t base_move = (go_fwd ? 1 : 0) | (go_bwd ? 2 : 0) | (go_left ? 4 : 0) | (go_right ? 8 : 0);
        uint8_t final_act = base_move;

        // Tier-1 + Tier-2 Adaptive sim_probe
        if (total_hazards > 0 || want_fire) {
            std::vector<uint8_t> cands1;
            cands1.reserve(9);
            cands1.push_back(base_move);
            const uint8_t basic_moves[9] = {0, 1, 2, 4, 8, 1|4, 1|8, 2|4, 2|8};
            for (uint8_t m : basic_moves) if (m != base_move) cands1.push_back(m);

            const int T1 = (num_tanks <= 4) ? 16 : 14;
            std::vector<uint8_t> plans1(cands1.size() * T1 * num_tanks, 0);
            for (size_t p = 0; p < cands1.size(); ++p) {
                for (int t = 0; t < T1; ++t) {
                    uint8_t act = cands1[p];
                    if (t == 0 && want_fire) act |= 16;
                    if (want_fire && weapon == "bullet" && equip_kind != "el_toro" && t >= 1 && t <= 2) act &= ~1;
                    plans1[(p * T1 + t) * num_tanks + my_idx] = act;
                }
            }
            fast_parse_probe(sim.probe_raw(plans1, num_tanks, T1, my_id), probe_results);

            bool tier1_base_safe = (!probe_results.empty() && !probe_results[0].hit);
            bool any_tier1_safe = false;
            for (const auto& pr : probe_results) if (!pr.hit) { any_tier1_safe = true; break; }

            if (tier1_base_safe) {
                double pred_rad = deg2rad(angle_deg + (((base_move & 8) ? 10.0 : 0.0) - ((base_move & 4) ? 10.0 : 0.0)) * 2.0);
                double spd = ((base_move & 1) ? 4.0 : 0.0) - ((base_move & 2) ? 2.5 : 0.0);
                double px = mx + std::sin(pred_rad) * spd * unit * 4.0;
                double py = my - std::cos(pred_rad) * spd * unit * 4.0;
                if (score_pos(base_move, px, py) > -300.0 && score_pos(base_move, mx, my) > -300.0) {
                    final_act = base_move;
                } else {
                    tier1_base_safe = false;
                }
            }

            if (!tier1_base_safe) {
                struct PlanDef { uint8_t p1; uint8_t p2; };
                std::vector<PlanDef> plan_defs;
                for (uint8_t m : cands1) plan_defs.push_back({m, m});
                if (!any_tier1_safe) {
                    static constexpr PlanDef EXTRA_PLANS[8] = {
                        {4, 1}, {8, 1}, {4, 2}, {8, 2},
                        {1|4, 1}, {1|8, 1}, {2|4, 2}, {2|8, 2}
                    };
                    for (const auto& ep : EXTRA_PLANS) plan_defs.push_back(ep);
                    const int T2 = (num_tanks <= 4) ? 18 : 16;
                    std::vector<uint8_t> plans2(plan_defs.size() * T2 * num_tanks, 0);
                    for (size_t p = 0; p < plan_defs.size(); ++p) {
                        for (int t = 0; t < T2; ++t) {
                            uint8_t act = (t < 4) ? plan_defs[p].p1 : plan_defs[p].p2;
                            if (t == 0 && want_fire) act |= 16;
                            if (want_fire && weapon == "bullet" && equip_kind != "el_toro" && t >= 1 && t <= 2) act &= ~1;
                            plans2[(p * T2 + t) * num_tanks + my_idx] = act;
                        }
                    }
                    fast_parse_probe(sim.probe_raw(plans2, num_tanks, T2, my_id), probe_results);
                }

                int chosen = 0;
                double best_score = -1e18;
                size_t n_res = std::min(probe_results.size(), plan_defs.size());
                for (size_t p = 0; p < n_res; ++p) {
                    double sc = probe_results[p].hit ? (probe_results[p].hit_tick * 1000.0) : 1000000.0;
                    if (p == 0) sc += 300.0;
                    else if (plan_defs[p].p1 == base_move) sc += 150.0;
                    else if ((plan_defs[p].p1 & 3) == (base_move & 3)) sc += 30.0;
                    if (plan_defs[p].p1 == plan_defs[p].p2) sc += 20.0;
                    if (plan_defs[p].p1 == 0 && plan_defs[p].p2 == 0) sc -= 10.0;

                    uint8_t m1 = plan_defs[p].p1;
                    double d_ang = ((m1 & 8) ? 10.0 : 0.0) - ((m1 & 4) ? 10.0 : 0.0);
                    double pred_rad = deg2rad(angle_deg + d_ang * 2.0);
                    double spd = ((m1 & 1) ? 4.0 : 0.0) - ((m1 & 2) ? 2.5 : 0.0);
                    double px = mx + std::sin(pred_rad) * spd * unit * 4.0;
                    double py = my - std::cos(pred_rad) * spd * unit * 4.0;
                    sc += score_pos(m1, px, py);

                    if (sc > best_score) {
                        best_score = sc;
                        chosen = static_cast<int>(p);
                    }
                }
                final_act = plan_defs[chosen].p1;
                if (chosen != 0 && !probe_results.empty() && probe_results[0].hit) {
                    mode_thought = "闪弹幕";
                    if (weapon == "remote" || weapon == "death_ray" || (weapon == "bullet" && equip_kind == "el_toro")) {
                        want_fire = false;
                    }
                }
                if (!probe_results.empty() && chosen < (int)probe_results.size() && probe_results[chosen].hit &&
                    probe_results[chosen].hit_tick <= 3 && want_fire) {
                    want_fire = false;
                }
            }
        } else {
            // Zero bullets/hazards, still check known_mines!
            double d_ang = ((base_move & 8) ? 10.0 : 0.0) - ((base_move & 4) ? 10.0 : 0.0);
            double pred_rad = deg2rad(angle_deg + d_ang * 2.0);
            double spd = ((base_move & 1) ? 4.0 : 0.0) - ((base_move & 2) ? 2.5 : 0.0);
            double px = mx + std::sin(pred_rad) * spd * unit * 4.0;
            double py = my - std::cos(pred_rad) * spd * unit * 4.0;
            if (min_mine_dist(px, py) < 0.44 * scale) {
                // Step away from known mine
                const uint8_t cands[7] = {0, 2, 1, 2|4, 2|8, 1|4, 1|8};
                double best_d = -1.0;
                for (uint8_t c : cands) {
                    double da = ((c & 8) ? 10.0 : 0.0) - ((c & 4) ? 10.0 : 0.0);
                    double pr = deg2rad(angle_deg + da * 2.0);
                    double sp = ((c & 1) ? 4.0 : 0.0) - ((c & 2) ? 2.5 : 0.0);
                    double cx = mx + std::sin(pr) * sp * unit * 4.0;
                    double cy = my - std::cos(pr) * sp * unit * 4.0;
                    double md = min_mine_dist(cx, cy);
                    if (md > best_d) { best_d = md; final_act = c; }
                }
                mode_thought = "避隐雷";
            }
        }

        if (want_fire) {
            final_act |= 16;
            if (weapon == "bullet" && equip_kind != "el_toro") {
                ticks_since_bullet_fire = 0;
            }
        }

        out["forward"] = (final_act & 1) != 0;
        out["backward"] = (final_act & 2) != 0;
        out["left"] = (final_act & 4) != 0;
        out["right"] = (final_act & 8) != 0;
        out["fire"] = (final_act & 16) != 0;

        if ((tick - last_thought_tick >= 5) && mode_thought != last_thought) {
            out["thought"] = mode_thought;
            last_thought = mode_thought;
            last_thought_tick = tick;
        }

        if (has_team && tick - last_say_tick >= 5) {
            if (want_fire && weapon == "mine") {
                char buf[64];
                double rad = deg2rad(angle_deg);
                double dxm = mx - std::sin(rad) * 0.42 * scale;
                double dym = my + std::cos(rad) * 0.42 * scale;
                std::snprintf(buf, sizeof(buf), "MINE:%.1f,%.1f", dxm, dym);
                out["say"] = std::string(buf);
                last_say_tick = tick;
            } else if (nearby_enemies >= 2 && tick % 20 == 0) {
                out["say"] = "HELP:" + std::to_string(my_cell);
                last_say_tick = tick;
            } else if (best_enemy_idx >= 0 && (tick == 0 || tick % 30 == 0)) {
                out["say"] = "TGT:" + std::to_string(all_tanks[best_enemy_idx].id);
                last_say_tick = tick;
            }
        }

        std::cout << out.dump() << '\n' << std::flush;
    }

    return 0;
}
