// ApexTank v1 - Pure-4399 v4.0 Black-Box Bot (C++17 + native libtank_sim.so)
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <limits>
#include <queue>
#include <sstream>
#include <string>
#include <utility>
#include <vector>

#include "json.hpp"
#include "tank_sim.h"

using json = nlohmann::json;

namespace {

constexpr double PI = 3.14159265358979323846;
constexpr uint8_t K_F = 1;
constexpr uint8_t K_B = 2;
constexpr uint8_t K_L = 4;
constexpr uint8_t K_R = 8;
constexpr uint8_t K_FIRE = 16;

inline double norm_deg(double a) {
    a = std::fmod(a, 360.0);
    if (a < 0.0) a += 360.0;
    return a;
}

inline double angle_diff(double target, double current) {
    return std::fmod(target - current + 540.0, 360.0) - 180.0;
}

inline double dir_deg(double dx, double dy) {
    return norm_deg(std::atan2(dx, -dy) * 180.0 / PI);
}

inline double dist2(double x1, double y1, double x2, double y2) {
    double dx = x2 - x1, dy = y2 - y1;
    return dx * dx + dy * dy;
}

inline double dist_pt_seg(double px, double py, double x1, double y1, double x2, double y2) {
    double vx = x2 - x1, vy = y2 - y1;
    double wx = px - x1, wy = py - y1;
    double len2 = vx * vx + vy * vy;
    if (len2 < 1e-9) return std::hypot(px - x1, py - y1);
    double t = std::clamp((wx * vx + wy * vy) / len2, 0.0, 1.0);
    return std::hypot(px - (x1 + t * vx), py - (y1 + t * vy));
}

struct MazeGrid {
    int w = 0;
    int h = 0;
    double scale = 64.0;
    double half_wall = 4.0;
    int cached_round = -1;
    size_t cached_wall_count = 0;
    // wall_v[gx][gy] = vertical wall between (gx-1, gy) and (gx, gy), gx in 0..w, gy in 0..h-1
    // wall_h[gx][gy] = horizontal wall between (gx, gy-1) and (gx, gy), gx in 0..w-1, gy in 0..h
    std::vector<uint8_t> wall_v;
    std::vector<uint8_t> wall_h;

    void build(int round, const json& maze) {
        int mw = maze.value("width", 0);
        int mh = maze.value("height", 0);
        double ms = maze.value("scale", 64.0);
        size_t wc = maze.contains("walls") && maze["walls"].is_array() ? maze["walls"].size() : 0;
        if (round == cached_round && mw == w && mh == h && wc == cached_wall_count && mw > 0) {
            return;
        }
        w = mw;
        h = mh;
        scale = ms;
        half_wall = std::floor(scale / 16.0);
        cached_round = round;
        cached_wall_count = wc;
        wall_v.assign((w + 1) * h, 0);
        wall_h.assign(w * (h + 1), 0);
        // Outer boundary walls
        for (int y = 0; y < h; ++y) {
            wall_v[0 * h + y] = 1;
            wall_v[w * h + y] = 1;
        }
        for (int x = 0; x < w; ++x) {
            wall_h[x * (h + 1) + 0] = 1;
            wall_h[x * (h + 1) + h] = 1;
        }
        if (maze.contains("walls") && maze["walls"].is_array()) {
            for (const auto& seg : maze["walls"]) {
                if (!seg.is_array() || seg.size() < 4) continue;
                double x1 = seg[0].get<double>();
                double y1 = seg[1].get<double>();
                double x2 = seg[2].get<double>();
                double y2 = seg[3].get<double>();
                if (std::fabs(x1 - x2) < 0.25 * scale) {
                    int gx = static_cast<int>(std::llround(((x1 + x2) * 0.5) / scale));
                    int y_lo = static_cast<int>(std::llround(std::min(y1, y2) / scale));
                    int y_hi = static_cast<int>(std::llround(std::max(y1, y2) / scale));
                    if (gx >= 0 && gx <= w) {
                        for (int gy = std::max(0, y_lo); gy < std::min(h, y_hi); ++gy) {
                            wall_v[gx * h + gy] = 1;
                        }
                    }
                } else if (std::fabs(y1 - y2) < 0.25 * scale) {
                    int gy = static_cast<int>(std::llround(((y1 + y2) * 0.5) / scale));
                    int x_lo = static_cast<int>(std::llround(std::min(x1, x2) / scale));
                    int x_hi = static_cast<int>(std::llround(std::max(x1, x2) / scale));
                    if (gy >= 0 && gy <= h) {
                        for (int gx = std::max(0, x_lo); gx < std::min(w, x_hi); ++gx) {
                            wall_h[gx * (h + 1) + gy] = 1;
                        }
                    }
                }
            }
        }
    }

    inline int cell_x(double x) const {
        return std::clamp(static_cast<int>(std::floor(x / scale)), 0, std::max(0, w - 1));
    }
    inline int cell_y(double y) const {
        return std::clamp(static_cast<int>(std::floor(y / scale)), 0, std::max(0, h - 1));
    }
    inline int cell_id(int cx, int cy) const { return cy * w + cx; }

    inline bool can_move(int cx, int cy, int dir) const {
        // 0:N, 1:E, 2:S, 3:W
        if (dir == 0) return cy > 0 && !wall_h[cx * (h + 1) + cy];
        if (dir == 1) return cx + 1 < w && !wall_v[(cx + 1) * h + cy];
        if (dir == 2) return cy + 1 < h && !wall_h[cx * (h + 1) + (cy + 1)];
        if (dir == 3) return cx > 0 && !wall_v[cx * h + cy];
        return false;
    }

    // BFS from a single source cell
    void bfs_from(int sx, int sy, std::vector<int>& dist, std::vector<int>& parent) const {
        int n = w * h;
        dist.assign(n, 999999);
        parent.assign(n, -1);
        if (w <= 0 || h <= 0) return;
        std::queue<int> q;
        int s = cell_id(sx, sy);
        dist[s] = 0;
        q.push(s);
        static constexpr int dx[4] = {0, 1, 0, -1};
        static constexpr int dy[4] = {-1, 0, 1, 0};
        while (!q.empty()) {
            int u = q.front();
            q.pop();
            int ux = u % w, uy = u / w;
            int du = dist[u] + 1;
            for (int d = 0; d < 4; ++d) {
                if (!can_move(ux, uy, d)) continue;
                int nx = ux + dx[d], ny = uy + dy[d];
                int v = cell_id(nx, ny);
                if (du < dist[v]) {
                    dist[v] = du;
                    parent[v] = u;
                    q.push(v);
                }
            }
        }
    }

    // Check clear line of sight between two points (with optional margin)
    bool has_los(double x1, double y1, double x2, double y2) const {
        double dx = x2 - x1, dy = y2 - y1;
        double d = std::hypot(dx, dy);
        if (d < 1e-3) return true;
        int steps = std::max(2, static_cast<int>(std::ceil(d / (scale * 0.12))));
        int prev_cx = cell_x(x1), prev_cy = cell_y(y1);
        for (int i = 1; i <= steps; ++i) {
            double t = static_cast<double>(i) / steps;
            double px = x1 + dx * t;
            double py = y1 + dy * t;
            int cx = cell_x(px), cy = cell_y(py);
            if (cx != prev_cx || cy != prev_cy) {
                int dcx = cx - prev_cx, dcy = cy - prev_cy;
                if (std::abs(dcx) + std::abs(dcy) == 1) {
                    int dir = (dcy == -1) ? 0 : (dcx == 1) ? 1 : (dcy == 1) ? 2 : 3;
                    if (!can_move(prev_cx, prev_cy, dir)) return false;
                } else {
                    // Diagonal corner crossing: require at least one open L-path and check corner wall
                    bool p1 = (dcx > 0 ? can_move(prev_cx, prev_cy, 1) : can_move(prev_cx, prev_cy, 3)) &&
                              (dcy > 0 ? can_move(cx, prev_cy, 2) : can_move(cx, prev_cy, 0));
                    bool p2 = (dcy > 0 ? can_move(prev_cx, prev_cy, 2) : can_move(prev_cx, prev_cy, 0)) &&
                              (dcx > 0 ? can_move(prev_cx, cy, 1) : can_move(prev_cx, cy, 3));
                    if (!p1 || !p2) return false;
                }
                prev_cx = cx;
                prev_cy = cy;
            }
        }
        return true;
    }

    // Raycast with wall reflections (used for laser 560-unit prediction & fast geometric checks)
    struct RaySeg {
        double x1, y1, x2, y2;
        double cum_start, cum_end;
    };

    std::vector<RaySeg> trace_ray(double sx, double sy, double angle_deg, double max_len, int max_bounces = 10) const {
        std::vector<RaySeg> segs;
        double rad = angle_deg * PI / 180.0;
        double vx = std::sin(rad);
        double vy = -std::cos(rad);
        double x = sx, y = sy;
        double rem = max_len;
        double cum = 0.0;
        double step_size = std::max(1.5, scale * 0.04);

        for (int b = 0; b <= max_bounces && rem > 1e-3; ++b) {
            double seg_x0 = x, seg_y0 = y;
            double seg_start = cum;
            bool bounced = false;
            while (rem > 1e-3) {
                double ds = std::min(step_size, rem);
                double nx = x + vx * ds;
                double ny = y + vy * ds;
                int cx0 = cell_x(x), cy0 = cell_y(y);
                int cx1 = cell_x(nx), cy1 = cell_y(ny);
                bool hit_x = false, hit_y = false;

                // Check outer boundaries
                if (nx <= half_wall || nx >= w * scale - half_wall) hit_x = true;
                if (ny <= half_wall || ny >= h * scale - half_wall) hit_y = true;

                // Check grid wall thickness around vertical/horizontal walls
                if (!hit_x) {
                    int gx = static_cast<int>(std::llround(nx / scale));
                    if (gx >= 0 && gx <= w && std::fabs(nx - gx * scale) <= half_wall) {
                        int cy_check = cell_y(ny);
                        if (wall_v[gx * h + cy_check]) hit_x = true;
                    }
                }
                if (!hit_y) {
                    int gy = static_cast<int>(std::llround(ny / scale));
                    if (gy >= 0 && gy <= h && std::fabs(ny - gy * scale) <= half_wall) {
                        int cx_check = cell_x(nx);
                        if (wall_h[cx_check * (h + 1) + gy]) hit_y = true;
                    }
                }
                if (!hit_x && !hit_y && (cx1 != cx0 || cy1 != cy0)) {
                    if (cx1 > cx0 && !can_move(cx0, cy0, 1)) hit_x = true;
                    if (cx1 < cx0 && !can_move(cx0, cy0, 3)) hit_x = true;
                    if (cy1 > cy0 && !can_move(cx0, cy0, 2)) hit_y = true;
                    if (cy1 < cy0 && !can_move(cx0, cy0, 0)) hit_y = true;
                }

                if (hit_x || hit_y) {
                    segs.push_back({seg_x0, seg_y0, x, y, seg_start, cum});
                    if (hit_x) vx = -vx;
                    if (hit_y) vy = -vy;
                    bounced = true;
                    break;
                }
                x = nx;
                y = ny;
                cum += ds;
                rem -= ds;
            }
            if (!bounced) {
                segs.push_back({seg_x0, seg_y0, x, y, seg_start, cum});
                break;
            }
        }
        return segs;
    }
};

struct TankInfo {
    int id = -1;
    int list_idx = -1;
    int team = -1; // -1 means FFA (no team)
    bool alive = false;
    bool is_me = false;
    bool is_ally = false;
    bool is_enemy = false;
    bool control_locked = false;
    double x = 0.0, y = 0.0, angle = 0.0;
    std::string weapon = "bullet";
    std::string equip_kind = "";
    int shield_impacts_left = 0;
    std::string toro_phase = "";
    int live_bullets = 0;
    int max_bullets = 5;
    int mines_left = 0;
};

struct RememberedMine {
    double x = 0.0, y = 0.0;
    int owner = -1;
    int seen_tick = 0;
    bool armed = false;
    int deadly_delay = 0;
};

struct BotState {
    int last_round = -1;
    bool warmed_up = false;
    bool prev_fire = false;
    int ticks_since_bullet_fire = 100;
    int last_say_tick = -100;
    int last_thought_tick = -100;
    std::string last_thought = "";
    double last_x = 0.0, last_y = 0.0;
    int stuck_ticks = 0;
    int unstick_ticks = 0;
    int unstick_dir = 1;
    int team_focus_enemy_id = -1;
    int team_focus_tick = -100;
    int claimed_crate_cx = -1, claimed_crate_cy = -1, claimed_crate_tick = -100;
    std::vector<RememberedMine> mines;
    MazeGrid maze;

    void reset_round(int r) {
        last_round = r;
        prev_fire = false;
        ticks_since_bullet_fire = 100;
        last_say_tick = -100;
        last_thought_tick = -100;
        last_thought = "";
        stuck_ticks = 0;
        unstick_ticks = 0;
        team_focus_enemy_id = -1;
        team_focus_tick = -100;
        claimed_crate_cx = -1;
        claimed_crate_cy = -1;
        claimed_crate_tick = -100;
        mines.clear();
    }
};

struct TraceHit {
    bool ok = false;
    int hit_tank = -1; // -1 if null
    bool hit_shield = false;
    bool expired = false;
    int bounces = 0;
    int ticks = 999;
    double end_x = 0.0, end_y = 0.0;
};

TraceHit parse_trace_hit(const std::string& s) {
    TraceHit r;
    json j = json::parse(s, nullptr, false);
    if (j.is_discarded()) return r;
    r.ok = j.value("ok", false);
    if (j.contains("hit_tank") && !j["hit_tank"].is_null()) {
        r.hit_tank = j["hit_tank"].get<int>();
    }
    r.hit_shield = j.value("hit_shield", false);
    r.expired = j.value("expired", false);
    r.bounces = j.value("bounces", 0);
    r.ticks = j.value("ticks", 999);
    if (j.contains("end") && j["end"].is_array() && j["end"].size() >= 2) {
        r.end_x = j["end"][0].get<double>();
        r.end_y = j["end"][1].get<double>();
    }
    return r;
}

struct Plan {
    uint8_t first_key;
    uint8_t second_key;
    int switch_tick;
    const char* name;
};

// 18 diverse movement plans for exact simulator survival probing
const std::array<Plan, 18> kPlans = {{
    {0,           0,           99, "hold"},
    {K_F,         K_F,         99, "F"},
    {K_B,         K_B,         99, "B"},
    {K_L,         K_L,         99, "L"},
    {K_R,         K_R,         99, "R"},
    {K_F | K_L,   K_F | K_L,   99, "FL"},
    {K_F | K_R,   K_F | K_R,   99, "FR"},
    {K_B | K_L,   K_B | K_L,   99, "BL"},
    {K_B | K_R,   K_B | K_R,   99, "BR"},
    {K_L,         K_F,          3, "L3F"},
    {K_R,         K_F,          3, "R3F"},
    {K_L,         K_B,          3, "L3B"},
    {K_R,         K_B,          3, "R3B"},
    {K_L,         K_F,          6, "L6F"},
    {K_R,         K_F,          6, "R6F"},
    {K_F,         K_B,          3, "F3B"},
    {K_B,         K_F,          3, "B3F"},
    {K_F | K_L,   K_F,          4, "FL4F"},
}};

std::vector<int> run_probe_plans(
    const tank_sim::SimClient& sim,
    int stride,
    int my_idx,
    int my_id,
    int horizon,
    uint8_t tick0_or_mask = 0) {
    const int nplans = static_cast<int>(kPlans.size());
    std::vector<uint8_t> packed(nplans * horizon * stride, 0);
    for (int p = 0; p < nplans; ++p) {
        for (int t = 0; t < horizon; ++t) {
            uint8_t k = (t < kPlans[p].switch_tick) ? kPlans[p].first_key : kPlans[p].second_key;
            if (t == 0) k |= tick0_or_mask;
            packed[(p * horizon + t) * stride + my_idx] = k;
        }
    }
    std::string res_str = sim.probe_raw(packed, static_cast<uint32_t>(stride), static_cast<uint32_t>(horizon), my_id);
    std::vector<int> hit_ticks(nplans, 999);
    json j = json::parse(res_str, nullptr, false);
    if (!j.is_discarded() && j.contains("results") && j["results"].is_array()) {
        const auto& arr = j["results"];
        for (size_t i = 0; i < arr.size() && i < static_cast<size_t>(nplans); ++i) {
            if (arr[i].contains("hit_tick") && !arr[i]["hit_tick"].is_null()) {
                hit_ticks[i] = arr[i]["hit_tick"].get<int>();
            }
        }
    }
    return hit_ticks;
}

// Check single action safety (e.g. firing this tick + best follow-up move)
bool is_fire_safe_probe(
    const tank_sim::SimClient& sim,
    int stride,
    int my_idx,
    int my_id,
    uint8_t move_key,
    int horizon) {
    // Test 3 follow-up plans after firing on tick 0: keep move_key (without F if bullet), hold, B
    const int nplans = 3;
    std::vector<uint8_t> packed(nplans * horizon * stride, 0);
    uint8_t follow[3] = {static_cast<uint8_t>(move_key & ~K_F), 0, K_B};
    for (int p = 0; p < nplans; ++p) {
        for (int t = 0; t < horizon; ++t) {
            uint8_t k = (t == 0) ? (move_key | K_FIRE) : follow[p];
            packed[(p * horizon + t) * stride + my_idx] = k;
        }
    }
    std::string res_str = sim.probe_raw(packed, static_cast<uint32_t>(stride), static_cast<uint32_t>(horizon), my_id);
    json j = json::parse(res_str, nullptr, false);
    if (j.is_discarded() || !j.contains("results") || !j["results"].is_array()) return true;
    for (const auto& r : j["results"]) {
        if (!r.contains("hit_tick") || r["hit_tick"].is_null()) {
            return true; // At least one safe escape exists after firing
        }
    }
    return false;
}

// Evaluate if a laser ray at angle_deg hits an enemy without hitting self/ally
struct LaserEval {
    bool hits_enemy = false;
    bool hits_friendly = false;
    double enemy_dist = 1e9;
    int enemy_id = -1;
};

LaserEval evaluate_laser_ray(
    const MazeGrid& maze,
    double mx, double my, double angle_deg,
    const std::vector<TankInfo>& tanks,
    double scale) {
    LaserEval ev;
    double unit = scale / 50.0;
    double rad = angle_deg * PI / 180.0;
    double muzzle = 0.28125 * scale;
    double sx = mx + std::sin(rad) * muzzle;
    double sy = my - std::cos(rad) * muzzle;
    double max_len = 560.0 * unit;
    double deadly_skip = 7.0 * unit;
    double hit_r = 0.20 * scale; // conservative hull radius

    auto segs = maze.trace_ray(sx, sy, angle_deg, max_len, 12);
    for (const auto& s : segs) {
        if (s.cum_end <= deadly_skip) continue;
        for (const auto& t : tanks) {
            if (!t.alive) continue;
            double d = dist_pt_seg(t.x, t.y, s.x1, s.y1, s.x2, s.y2);
            double thresh = (t.is_me || t.is_ally) ? (0.25 * scale) : hit_r;
            if (d <= thresh) {
                // Skip self on the very first segment near muzzle
                if (t.is_me && s.cum_start < 15.0 * unit) continue;
                double along = s.cum_start + std::hypot(t.x - s.x1, t.y - s.y1);
                if (along <= deadly_skip) continue;
                if (t.is_me || t.is_ally) {
                    ev.hits_friendly = true;
                    return ev;
                } else {
                    if (along < ev.enemy_dist) {
                        ev.hits_enemy = true;
                        ev.enemy_dist = along;
                        ev.enemy_id = t.id;
                    }
                }
            }
        }
        if (ev.hits_enemy) break;
    }
    return ev;
}

// Evaluate if death_ray (passes through inner walls, curves slightly toward nearest ahead tank) hits enemy safely
bool evaluate_death_ray(
    double mx, double my, double angle_deg,
    const std::vector<TankInfo>& tanks,
    double scale) {
    double rad = angle_deg * PI / 180.0;
    double fx = std::sin(rad), fy = -std::cos(rad);
    bool hits_enemy = false;
    for (const auto& t : tanks) {
        if (!t.alive || t.is_me) continue;
        double dx = t.x - mx, dy = t.y - my;
        double dist = std::hypot(dx, dy);
        if (dist < 1e-3) continue;
        double proj = dx * fx + dy * fy;
        if (proj <= 0.0) continue; // behind us
        double perp = std::fabs(dx * (-fy) + dy * fx);
        // Death ray curves with min radius 650 units = 13*scale, so at distance d it can bend ~ d^2 / (2*R)
        double max_bend = std::min(1.2 * scale, (proj * proj) / (2.0 * 13.0 * scale));
        if (t.is_ally) {
            if (perp < 0.45 * scale + max_bend * 0.5) return false; // don't fry ally
        } else {
            if (perp < 0.28 * scale + max_bend * 0.7 && dist < 8.0 * scale) {
                hits_enemy = true;
            }
        }
    }
    return hits_enemy;
}

} // namespace

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    tank_sim::SimClient sim;
    sim.rules();

    BotState st;
    std::string line;

    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        auto t_start = std::chrono::steady_clock::now();

        json obs = json::parse(line, nullptr, false);
        if (obs.is_discarded()) continue;
        std::string type = obs.value("type", "");
        if (type == "end") break;
        if (type != "tick") continue;

        int round = obs.value("round", 0);
        int tick = obs.value("tick", 0);
        if (round != st.last_round) {
            st.reset_round(round);
        }

        json out = {
            {"round", round},
            {"tick", tick},
            {"forward", false},
            {"backward", false},
            {"left", false},
            {"right", false},
            {"fire", false},
        };

        int my_id = obs.value("my_id", 0);
        std::string phase = obs.value("phase", "playing");
        std::string mode = obs.value("mode", "classic");

        // Parse maze
        if (obs.contains("maze") && obs["maze"].is_object()) {
            st.maze.build(round, obs["maze"]);
        }
        double scale = st.maze.scale;
        double unit = scale / 50.0;

        // Parse tanks
        std::vector<TankInfo> tanks;
        int my_idx = -1;
        int my_team = -1;
        if (obs.contains("tanks") && obs["tanks"].is_array()) {
            int idx = 0;
            for (const auto& t : obs["tanks"]) {
                TankInfo ti;
                ti.id = t.value("id", idx);
                ti.list_idx = idx;
                if (t.contains("team") && !t["team"].is_null()) {
                    ti.team = t["team"].get<int>();
                }
                ti.alive = t.value("alive", false);
                ti.control_locked = t.value("control_locked", false);
                ti.x = t.value("x", 0.0);
                ti.y = t.value("y", 0.0);
                ti.angle = t.value("angle", 0.0);
                ti.weapon = t.value("weapon", "bullet");
                ti.live_bullets = t.value("live_bullets", 0);
                ti.mines_left = t.value("mines_left", 0);
                if (t.contains("equipment") && t["equipment"].is_object()) {
                    ti.equip_kind = t["equipment"].value("kind", "");
                    if (ti.equip_kind == "shield") {
                        ti.shield_impacts_left = t["equipment"].value("impacts_left", 0);
                    } else if (ti.equip_kind == "el_toro") {
                        ti.toro_phase = t["equipment"].value("phase", "");
                    }
                }
                if (ti.id == my_id) {
                    ti.is_me = true;
                    my_idx = idx;
                    my_team = ti.team;
                }
                tanks.push_back(ti);
                idx++;
            }
        }

        // Merge obs["me"] private fields
        bool trigger_latched = false;
        bool gatling_active = false;
        int gatling_shots_left = 0;
        bool gatling_spinning = false;
        bool has_my_frag = false;
        double frag_x = 0, frag_y = 0, frag_vx = 0, frag_vy = 0;
        bool frag_can_detonate = false;
        bool has_my_rc = false;
        double rc_x = 0, rc_y = 0, rc_angle = 0, rc_vx = 0, rc_vy = 0;

        if (my_idx >= 0 && obs.contains("me") && obs["me"].is_object()) {
            const auto& m = obs["me"];
            auto& me = tanks[my_idx];
            me.alive = m.value("alive", me.alive);
            me.x = m.value("x", me.x);
            me.y = m.value("y", me.y);
            me.angle = m.value("angle", me.angle);
            me.weapon = m.value("weapon", me.weapon);
            me.control_locked = m.value("control_locked", me.control_locked);
            me.live_bullets = m.value("live_bullets", me.live_bullets);
            me.max_bullets = m.value("max_bullets", 5);
            me.mines_left = m.value("mines_left", me.mines_left);
            trigger_latched = m.value("trigger_latched", false);
            if (m.contains("team") && !m["team"].is_null()) {
                me.team = m["team"].get<int>();
                my_team = me.team;
            }
            if (m.contains("equipment") && m["equipment"].is_object()) {
                me.equip_kind = m["equipment"].value("kind", "");
                if (me.equip_kind == "shield") {
                    me.shield_impacts_left = m["equipment"].value("impacts_left", 0);
                } else if (me.equip_kind == "el_toro") {
                    me.toro_phase = m["equipment"].value("phase", "");
                }
            } else if (m.contains("equipment") && m["equipment"].is_null()) {
                me.equip_kind = "";
            }
            if (m.contains("gatling") && m["gatling"].is_object()) {
                gatling_active = m["gatling"].value("active", false);
                gatling_shots_left = m["gatling"].value("shots_left", 0);
                gatling_spinning = m["gatling"].value("spinning", false);
            }
            if (m.contains("my_frag") && m["my_frag"].is_object()) {
                has_my_frag = true;
                frag_x = m["my_frag"].value("x", 0.0);
                frag_y = m["my_frag"].value("y", 0.0);
                frag_vx = m["my_frag"].value("vx", 0.0);
                frag_vy = m["my_frag"].value("vy", 0.0);
                frag_can_detonate = m["my_frag"].value("can_detonate", false);
            }
            if (m.contains("my_rc_missile") && m["my_rc_missile"].is_object()) {
                has_my_rc = true;
                rc_x = m["my_rc_missile"].value("x", 0.0);
                rc_y = m["my_rc_missile"].value("y", 0.0);
                rc_angle = m["my_rc_missile"].value("angle", 0.0);
                rc_vx = m["my_rc_missile"].value("vx", 0.0);
                rc_vy = m["my_rc_missile"].value("vy", 0.0);
            }
        }

        for (auto& t : tanks) {
            if (t.is_me) continue;
            if (my_team >= 0 && t.team == my_team) {
                t.is_ally = true;
            } else {
                t.is_enemy = true;
            }
        }

        if (my_idx < 0 || !tanks[my_idx].alive) {
            st.prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        const auto& me = tanks[my_idx];
        const int stride = static_cast<int>(tanks.size());

        // Track mine memory from mines[], events[], and team_msgs[]
        if (obs.contains("mines") && obs["mines"].is_array()) {
            for (const auto& mn : obs["mines"]) {
                double mx = mn.value("x", 0.0), my = mn.value("y", 0.0);
                int owner = mn.value("owner", -1);
                bool armed = mn.value("armed", false);
                int dd = mn.value("deadly_delay", 0);
                bool found = false;
                for (auto& rm : st.mines) {
                    if (dist2(rm.x, rm.y, mx, my) < (0.35 * scale) * (0.35 * scale)) {
                        rm.x = mx; rm.y = my; rm.seen_tick = tick; rm.armed = armed; rm.deadly_delay = dd;
                        found = true;
                        break;
                    }
                }
                if (!found) {
                    st.mines.push_back({mx, my, owner, tick, armed, dd});
                }
            }
        }
        if (obs.contains("events") && obs["events"].is_array()) {
            for (const auto& ev : obs["events"]) {
                std::string ek = ev.value("kind", "");
                if (ek == "detonated" && ev.value("weapon", "") == "mine") {
                    double dx = ev.value("x", 0.0), dy = ev.value("y", 0.0);
                    st.mines.erase(std::remove_if(st.mines.begin(), st.mines.end(), [&](const RememberedMine& rm) {
                        return dist2(rm.x, rm.y, dx, dy) < (0.5 * scale) * (0.5 * scale);
                    }), st.mines.end());
                } else if (ek == "weapon_fired" && ev.value("owner", -1) == my_id && ev.value("weapon", "") == "bullet") {
                    st.ticks_since_bullet_fire = 0;
                }
            }
        }
        st.ticks_since_bullet_fire++;

        // Parse incoming team messages
        if (obs.contains("team_msgs") && obs["team_msgs"].is_array()) {
            for (const auto& tm : obs["team_msgs"]) {
                std::string txt = tm.value("text", "");
                int ttick = tm.value("tick", tick);
                // Format: "集火#ID @(cx,cy)" or "雷 @(cx,cy)" or "箱 @(cx,cy)"
                int id_val = -1, cx_val = -1, cy_val = -1;
                if (std::sscanf(txt.c_str(), "T%d @(%d,%d)", &id_val, &cx_val, &cy_val) >= 1) {
                    st.team_focus_enemy_id = id_val;
                    st.team_focus_tick = ttick;
                } else if (std::sscanf(txt.c_str(), "M @(%d,%d)", &cx_val, &cy_val) == 2) {
                    double wx = (cx_val + 0.5) * scale;
                    double wy = (cy_val + 0.5) * scale;
                    bool found = false;
                    for (const auto& rm : st.mines) {
                        if (dist2(rm.x, rm.y, wx, wy) < (0.6 * scale) * (0.6 * scale)) { found = true; break; }
                    }
                    if (!found) st.mines.push_back({wx, wy, -1, tick, false, 0});
                } else if (std::sscanf(txt.c_str(), "C @(%d,%d)", &cx_val, &cy_val) == 2) {
                    st.claimed_crate_cx = cx_val;
                    st.claimed_crate_cy = cy_val;
                    st.claimed_crate_tick = ttick;
                }
            }
        }

        // Load observation into native simulator
        sim.load_obs(line);
        if (!st.warmed_up) {
            sim.trace_bullet_hit(me.x, me.y, 0.0, -0.09 * scale, my_id, 5, 250);
            st.warmed_up = true;
        }

        // Stuck detection
        if (tick > 2 && !me.control_locked) {
            if (std::hypot(me.x - st.last_x, me.y - st.last_y) < 0.015 * scale) {
                st.stuck_ticks++;
            } else {
                st.stuck_ticks = 0;
            }
        } else {
            st.stuck_ticks = 0;
        }
        st.last_x = me.x;
        st.last_y = me.y;
        if (st.stuck_ticks >= 7 && st.unstick_ticks == 0) {
            st.unstick_ticks = 6;
            st.unstick_dir = (tick % 2 == 0) ? 1 : -1;
            st.stuck_ticks = 0;
        }

        // BFS from my position
        int my_cx = st.maze.cell_x(me.x);
        int my_cy = st.maze.cell_y(me.y);
        std::vector<int> bfs_dist, bfs_parent;
        st.maze.bfs_from(my_cx, my_cy, bfs_dist, bfs_parent);

        // Find alive enemies and allies
        const TankInfo* nearest_enemy = nullptr;
        double best_enemy_score = 1e18;
        int alive_enemies = 0;
        for (const auto& t : tanks) {
            if (!t.alive || !t.is_enemy) continue;
            alive_enemies++;
            int ecx = st.maze.cell_x(t.x), ecy = st.maze.cell_y(t.y);
            int md = bfs_dist[st.maze.cell_id(ecx, ecy)];
            double eu = std::hypot(t.x - me.x, t.y - me.y) / scale;
            double sc = md * 1.0 + eu * 0.25;
            // Team focus preference (slight bonus to coordinate fire)
            if (my_team >= 0 && t.id == st.team_focus_enemy_id && tick - st.team_focus_tick < 40) {
                sc -= 1.2;
            }
            if (sc < best_enemy_score) {
                best_enemy_score = sc;
                nearest_enemy = &t;
            }
        }

        // Helper: next waypoint cell along BFS path to (tx, ty)
        auto get_next_waypoint = [&](double tx, double ty) -> std::pair<double, double> {
            int tcx = st.maze.cell_x(tx), tcy = st.maze.cell_y(ty);
            if (tcx == my_cx && tcy == my_cy) return {tx, ty};
            if (st.maze.has_los(me.x, me.y, tx, ty) && std::hypot(tx - me.x, ty - me.y) < 3.0 * scale) {
                return {tx, ty};
            }
            int cur = st.maze.cell_id(tcx, tcy);
            int start = st.maze.cell_id(my_cx, my_cy);
            if (bfs_dist[cur] >= 999999) return {tx, ty};
            int next_cell = cur;
            int prev_cell = cur;
            int guard = 0;
            while (cur != start && bfs_parent[cur] != -1 && guard++ < 500) {
                prev_cell = next_cell;
                next_cell = cur;
                cur = bfs_parent[cur];
            }
            // Look 1 step further if clear LOS
            double wx = (next_cell % st.maze.w + 0.5) * scale;
            double wy = (next_cell / st.maze.w + 0.5) * scale;
            if (prev_cell != next_cell) {
                double px = (prev_cell % st.maze.w + 0.5) * scale;
                double py = (prev_cell / st.maze.w + 0.5) * scale;
                if (st.maze.has_los(me.x, me.y, px, py)) {
                    return {px, py};
                }
            }
            return {wx, wy};
        };

        // ------------------------------------------------------------------
        // SPECIAL CASE 1: Controlling Remote Missile (tank is control_locked)
        // ------------------------------------------------------------------
        if (has_my_rc) {
            uint8_t rc_key = 0;
            if (nearest_enemy) {
                // BFS from RC missile to nearest enemy
                int rcx = st.maze.cell_x(rc_x), rcy = st.maze.cell_y(rc_y);
                std::vector<int> rdist, rpar;
                st.maze.bfs_from(rcx, rcy, rdist, rpar);
                int ecx = st.maze.cell_x(nearest_enemy->x), ecy = st.maze.cell_y(nearest_enemy->y);
                double wx = nearest_enemy->x, wy = nearest_enemy->y;
                if (!(rcx == ecx && rcy == ecy) && !st.maze.has_los(rc_x, rc_y, wx, wy)) {
                    int cur = st.maze.cell_id(ecx, ecy);
                    int start = st.maze.cell_id(rcx, rcy);
                    if (rdist[cur] < 999999) {
                        int nxt = cur;
                        int g = 0;
                        while (cur != start && rpar[cur] != -1 && g++ < 500) {
                            nxt = cur;
                            cur = rpar[cur];
                        }
                        wx = (nxt % st.maze.w + 0.5) * scale;
                        wy = (nxt / st.maze.w + 0.5) * scale;
                    }
                }
                double want_deg = dir_deg(wx - rc_x, wy - rc_y);
                double vel_deg = (std::hypot(rc_vx, rc_vy) > 1e-3) ? dir_deg(rc_vx, rc_vy) : rc_angle;
                // Blend command angle and velocity angle for responsive turn without overshoot
                double eff_deg = vel_deg;
                double diff = angle_diff(want_deg, eff_deg);
                if (diff < -8.0) rc_key = K_L;
                else if (diff > 8.0) rc_key = K_R;
            }
            out["left"] = (rc_key & K_L) != 0;
            out["right"] = (rc_key & K_R) != 0;
            if (tick - st.last_thought_tick >= 5 || st.last_thought != "遥控导引") {
                out["thought"] = "遥控导引";
                st.last_thought = "遥控导引";
                st.last_thought_tick = tick;
            }
            st.prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        // ------------------------------------------------------------------
        // STEP 1: Exact Survival Probing via native simulator (sim_probe)
        // ------------------------------------------------------------------
        bool has_threats = !obs["bullets"].empty() || !obs["projectiles"].empty() ||
                           !obs["lasers"].empty() || !obs["death_rays"].empty() || !obs["mines"].empty();
        int probe_horizon = (stride >= 6) ? 14 : 18;
        std::vector<int> plan_hits(kPlans.size(), 999);
        if (has_threats) {
            plan_hits = run_probe_plans(sim, stride, my_idx, my_id, probe_horizon, 0);
        }

        bool hold_dies = (plan_hits[0] < 999);
        int safe_count = 0;
        int best_survive_plan = 0;
        for (size_t i = 0; i < kPlans.size(); ++i) {
            if (plan_hits[i] >= 999) safe_count++;
            if (plan_hits[i] > plan_hits[best_survive_plan]) {
                best_survive_plan = static_cast<int>(i);
            }
        }

        // Mine proximity danger score for a point (x, y)
        auto mine_danger_at = [&](double px, double py) -> double {
            double pen = 0.0;
            for (const auto& rm : st.mines) {
                double d = std::hypot(px - rm.x, py - rm.y);
                double safe_r = rm.armed ? (1.3 * scale) : (0.55 * scale);
                if (d < safe_r) {
                    pen += (safe_r - d) / scale * (rm.armed ? 120.0 : 50.0);
                }
            }
            return pen;
        };

        // ------------------------------------------------------------------
        // STEP 2: Check Aftermath Mode (last enemy dead -> PURE SURVIVAL!)
        // ------------------------------------------------------------------
        std::string desired_thought = "接敌推进";
        std::string desired_say = "";
        bool want_fire = false;
        uint8_t move_key = 0;

        if (phase == "aftermath" || alive_enemies == 0) {
            desired_thought = "残局保命";
            // Pick safest plan that also stays away from mines and bullets
            int chosen = 0;
            double best_s = -1e18;
            for (size_t i = 0; i < kPlans.size(); ++i) {
                double sc = (plan_hits[i] >= 999 ? 10000.0 : plan_hits[i] * 100.0);
                // Estimate position after 4 ticks
                uint8_t k0 = kPlans[i].first_key;
                double rad = me.angle * PI / 180.0;
                double step_d = (k0 & K_F) ? (0.32 * scale) : ((k0 & K_B) ? (-0.20 * scale) : 0.0);
                double nx = me.x + std::sin(rad) * step_d;
                double ny = me.y - std::cos(rad) * step_d;
                sc -= mine_danger_at(nx, ny);
                if (i == 0 && plan_hits[0] >= 999) sc += 5.0; // prefer holding if completely safe
                if (sc > best_s) { best_s = sc; chosen = static_cast<int>(i); }
            }
            move_key = kPlans[chosen].first_key;
            want_fire = false;
        } else {
            // ------------------------------------------------------------------
            // STEP 3: Choose Tactical Goal (Crate vs Enemy vs Dodge)
            // ------------------------------------------------------------------
            double goal_x = nearest_enemy->x;
            double goal_y = nearest_enemy->y;
            bool chasing_crate = false;
            int chosen_crate_cx = -1, chosen_crate_cy = -1;

            // Evaluate crates (especially valuable in classic/brawl when holding normal bullet)
            if (obs.contains("crates") && obs["crates"].is_array() && !obs["crates"].empty()) {
                bool want_weapon_crate = (me.weapon == "bullet");
                bool want_equip_crate = me.equip_kind.empty();
                double best_crate_sc = 1e18;
                for (const auto& cr : obs["crates"]) {
                    bool is_equip = cr.contains("equip") && !cr["equip"].is_null();
                    bool is_weapon = cr.contains("weapon") && !cr["weapon"].is_null();
                    if (is_weapon && !want_weapon_crate) continue;
                    if (is_equip && !want_equip_crate) continue;
                    if (is_equip && cr["equip"].get<std::string>() == "el_toro" && me.weapon != "bullet") continue;

                    double cx = cr.value("x", 0.0), cy = cr.value("y", 0.0);
                    int ccx = st.maze.cell_x(cx), ccy = st.maze.cell_y(cy);
                    int d = bfs_dist[st.maze.cell_id(ccx, ccy)];
                    if (d >= 999999) continue;
                    // Skip crate claimed by teammate recently unless we are right next to it
                    if (my_team >= 0 && ccx == st.claimed_crate_cx && ccy == st.claimed_crate_cy &&
                        tick - st.claimed_crate_tick < 35 && d > 1) {
                        continue;
                    }
                    double sc = d + std::hypot(cx - me.x, cy - me.y) / (scale * 4.0);
                    if (sc < best_crate_sc && d <= (mode == "brawl" ? 8 : 6)) {
                        best_crate_sc = sc;
                        goal_x = cx;
                        goal_y = cy;
                        chasing_crate = true;
                        chosen_crate_cx = ccx;
                        chosen_crate_cy = ccy;
                    }
                }
            }

            // ------------------------------------------------------------------
            // STEP 4: Weapon-Specific Aiming & Firing Decisions
            // ------------------------------------------------------------------
            bool has_aim_override = false;
            double aim_override_deg = me.angle;
            double enemy_dist = std::hypot(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
            bool enemy_los = st.maze.has_los(me.x, me.y, nearest_enemy->x, nearest_enemy->y);

            // Check if ally is close to a given angle/point
            auto ally_in_cone = [&](double ang_deg, double max_d, double half_cone_deg) -> bool {
                if (my_team < 0) return false;
                for (const auto& t : tanks) {
                    if (!t.alive || !t.is_ally) continue;
                    double d = std::hypot(t.x - me.x, t.y - me.y);
                    if (d > max_d) continue;
                    double ad = std::fabs(angle_diff(dir_deg(t.x - me.x, t.y - me.y), ang_deg));
                    if (ad < half_cone_deg && st.maze.has_los(me.x, me.y, t.x, t.y)) return true;
                }
                return false;
            };

            // 4A. Manual Frag Detonation (check BEFORE anything else if our frag is flying!)
            if (has_my_frag && frag_can_detonate) {
                double best_e_d = 1e9;
                bool e_los = false;
                for (const auto& t : tanks) {
                    if (!t.alive || !t.is_enemy) continue;
                    double d = std::hypot(t.x - frag_x, t.y - frag_y);
                    if (d < best_e_d) {
                        best_e_d = d;
                        e_los = st.maze.has_los(frag_x, frag_y, t.x, t.y);
                    }
                }
                double self_d = std::hypot(me.x - frag_x, me.y - frag_y);
                bool self_exposed = (self_d < 1.8 * scale && st.maze.has_los(frag_x, frag_y, me.x, me.y));
                bool ally_exposed = false;
                for (const auto& t : tanks) {
                    if (!t.alive || !t.is_ally) continue;
                    if (std::hypot(t.x - frag_x, t.y - frag_y) < 1.8 * scale &&
                        st.maze.has_los(frag_x, frag_y, t.x, t.y)) {
                        ally_exposed = true;
                        break;
                    }
                }
                if (!self_exposed && !ally_exposed && e_los && best_e_d < 1.9 * scale) {
                    want_fire = !st.prev_fire; // rising edge
                    desired_thought = "破片引爆";
                }
            }
            // 4B. Laser
            else if (me.weapon == "laser") {
                LaserEval cur_ev = evaluate_laser_ray(st.maze, me.x, me.y, me.angle, tanks, scale);
                if (cur_ev.hits_enemy && !cur_ev.hits_friendly) {
                    want_fire = !st.prev_fire;
                    desired_thought = "激光狙杀";
                } else {
                    // Scan 72 angles (every 5 deg) for a laser kill shot!
                    double best_deg = -1.0;
                    double best_cost = 1e9;
                    for (int a = 0; a < 360; a += 5) {
                        LaserEval ev = evaluate_laser_ray(st.maze, me.x, me.y, static_cast<double>(a), tanks, scale);
                        if (ev.hits_enemy && !ev.hits_friendly) {
                            double turn = std::fabs(angle_diff(static_cast<double>(a), me.angle));
                            double cost = turn * 3.0 + ev.enemy_dist / scale;
                            if (cost < best_cost) {
                                best_cost = cost;
                                best_deg = static_cast<double>(a);
                            }
                        }
                    }
                    if (best_deg >= 0.0) {
                        has_aim_override = true;
                        aim_override_deg = best_deg;
                        desired_thought = "激光瞄准";
                    }
                }
            }
            // 4C. Death Ray (passes inner walls, never hits self, locks tank 45 ticks!)
            else if (me.weapon == "death_ray") {
                double direct_deg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                bool safe_to_lock = (!hold_dies) && (plan_hits[0] >= 999);
                if (safe_to_lock && evaluate_death_ray(me.x, me.y, me.angle, tanks, scale)) {
                    want_fire = !st.prev_fire;
                    desired_thought = "死光齐射";
                } else if (safe_to_lock && enemy_dist < 7.5 * scale) {
                    has_aim_override = true;
                    aim_override_deg = direct_deg;
                    desired_thought = "死光锁定";
                }
            }
            // 4D. Gatling (warmup 10, 20 shots, HOLD fire until shots_left == 0 then release!)
            else if (me.weapon == "gatling") {
                if (gatling_active || gatling_spinning) {
                    if (gatling_shots_left > 0) {
                        // Keep holding fire and tracking enemy!
                        want_fire = true;
                        desired_thought = "加特林扫";
                        if (enemy_los) {
                            has_aim_override = true;
                            aim_override_deg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                        }
                    } else {
                        // All 20 shots done -> MUST release fire so weapon reverts to bullet!
                        want_fire = false;
                        desired_thought = "冷却收枪";
                    }
                } else {
                    // Decide when to start gatling warmup
                    double edeg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                    double diff = std::fabs(angle_diff(edeg, me.angle));
                    // Check we aren't facing a wall right in front of muzzle
                    double rad = me.angle * PI / 180.0;
                    double tx = me.x + std::sin(rad) * (0.55 * scale);
                    double ty = me.y - std::cos(rad) * (0.55 * scale);
                    bool wall_close = !st.maze.has_los(me.x, me.y, tx, ty);
                    if (!wall_close && enemy_los && enemy_dist < 4.5 * scale && diff < 25.0 &&
                        !ally_in_cone(me.angle, enemy_dist, 18.0)) {
                        want_fire = true;
                        desired_thought = "加特林预";
                    } else if (enemy_los && enemy_dist < 5.0 * scale) {
                        has_aim_override = true;
                        aim_override_deg = edeg;
                        desired_thought = "加特林瞄";
                    }
                }
            }
            // 4E. Frag Launcher (launch toward enemy or bank into enemy room)
            else if (me.weapon == "frag" && !has_my_frag) {
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                auto tr = parse_trace_hit(sim.trace_bullet_hit(
                    me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                    std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 55, 250));
                bool hits_enemy = (tr.ok && tr.hit_tank >= 0 && tr.hit_tank != my_id &&
                                   !(my_team >= 0 && tanks[0].id >= 0 && [&]() {
                                       for (const auto& t : tanks) if (t.id == tr.hit_tank && t.is_ally) return true;
                                       return false;
                                   }()));
                bool safe_dist = enemy_dist > 1.3 * scale;
                if (safe_dist && (hits_enemy || (enemy_los && std::fabs(angle_diff(dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y), me.angle)) < 12.0 && !ally_in_cone(me.angle, enemy_dist, 16.0)))) {
                    if (tr.hit_tank != my_id) {
                        want_fire = !st.prev_fire;
                        desired_thought = "发射破片";
                    }
                }
            }
            // 4F. Homing Missile (straight 50 ticks, then tracks nearest by maze path including self!)
            else if (me.weapon == "homing") {
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                auto tr = parse_trace_hit(sim.trace_bullet_hit(
                    me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                    std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 50, 250));
                if (tr.ok && tr.hit_tank != my_id) {
                    // Check if end of 50-tick straight flight is closer to an enemy than to us
                    double d_me = std::hypot(tr.end_x - me.x, tr.end_y - me.y);
                    double d_en = std::hypot(tr.end_x - nearest_enemy->x, tr.end_y - nearest_enemy->y);
                    bool direct_hit_enemy = (tr.hit_tank >= 0 && tr.hit_tank != my_id);
                    if (direct_hit_enemy || (d_en + 0.4 * scale < d_me && !ally_in_cone(me.angle, 2.5 * scale, 18.0))) {
                        want_fire = !st.prev_fire;
                        desired_thought = "追踪发射";
                    }
                }
            }
            // 4G. Remote Missile Launch (locks tank! Only launch when stationary is safe)
            else if (me.weapon == "remote" && !has_my_rc) {
                bool safe_stationary = (!hold_dies) && (plan_hits[0] >= 999);
                double rad = me.angle * PI / 180.0;
                double tx = me.x + std::sin(rad) * (0.65 * scale);
                double ty = me.y - std::cos(rad) * (0.65 * scale);
                bool front_clear = st.maze.has_los(me.x, me.y, tx, ty);
                if (safe_stationary && front_clear && enemy_dist > 1.2 * scale) {
                    want_fire = !st.prev_fire;
                    desired_thought = "发射遥控";
                }
            }
            // 4H. Mine (3 mines, slide backward ~0.42S, drop when enemy nearby or at choke point)
            else if (me.weapon == "mine" && me.mines_left > 0) {
                bool near_existing = false;
                for (const auto& rm : st.mines) {
                    if (std::hypot(me.x - rm.x, me.y - rm.y) < 1.1 * scale) {
                        near_existing = true;
                        break;
                    }
                }
                bool ally_behind = false;
                for (const auto& t : tanks) {
                    if (t.alive && t.is_ally && std::hypot(t.x - me.x, t.y - me.y) < 1.3 * scale) {
                        ally_behind = true;
                    }
                }
                if (!near_existing && !ally_behind && (enemy_dist < 4.0 * scale || tick % 25 == 0)) {
                    want_fire = !st.prev_fire;
                    desired_thought = "布雷封路";
                    if (my_team >= 0 && tick - st.last_say_tick >= 6) {
                        desired_say = "M @(" + std::to_string(my_cx) + "," + std::to_string(my_cy) + ") 雷区慎入";
                    }
                }
            }
            // 4I. El Toro Equipment (triggers on fire rising edge when weapon == bullet!)
            else if (me.weapon == "bullet" && me.equip_kind == "el_toro" && me.toro_phase == "ready") {
                double edeg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                double diff = std::fabs(angle_diff(edeg, me.angle));
                if (enemy_los && enemy_dist < 3.5 * scale && diff < 14.0 &&
                    !ally_in_cone(me.angle, enemy_dist, 22.0)) {
                    want_fire = !st.prev_fire;
                    desired_thought = "蛮牛冲锋";
                } else if (enemy_los && enemy_dist < 4.0 * scale) {
                    has_aim_override = true;
                    aim_override_deg = edeg;
                    desired_thought = "蛮牛蓄势";
                }
            }
            // 4J. Normal Bullet (exact simulator bank-shot & direct-shot aiming!)
            else if (me.weapon == "bullet") {
                bool can_shoot_slot = (me.live_bullets < me.max_bullets);
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;

                auto is_tank_ally = [&](int tid) -> bool {
                    if (my_team < 0) return false;
                    for (const auto& t : tanks) if (t.id == tid && t.is_ally) return true;
                    return false;
                };

                // 1) Test current muzzle angle
                TraceHit cur_tr;
                if (can_shoot_slot) {
                    cur_tr = parse_trace_hit(sim.trace_bullet_hit(
                        me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                        std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 85, 250));
                }

                bool cur_hits_enemy = cur_tr.ok && cur_tr.hit_tank >= 0 && cur_tr.hit_tank != my_id && !is_tank_ally(cur_tr.hit_tank);
                bool cur_hits_friendly = cur_tr.ok && (cur_tr.hit_tank == my_id || is_tank_ally(cur_tr.hit_tank));

                if (can_shoot_slot && cur_hits_enemy && !cur_hits_friendly && cur_tr.ticks <= 70) {
                    // Rising edge if latched, or press fire
                    want_fire = !trigger_latched;
                    desired_thought = (cur_tr.bounces > 0) ? "反弹狙击" : "直瞄开火";
                } else if (can_shoot_slot) {
                    // Check elapsed time before sweeping 36 angles
                    auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                        std::chrono::steady_clock::now() - t_start).count();
                    if (elapsed_ms < 8 && !hold_dies) {
                        double best_bank_deg = -1.0;
                        double best_bank_score = 1e9;
                        // Sweep 36 angles (10 deg step) for bank/direct kills
                        for (int a = 0; a < 360; a += 10) {
                            double arad = a * PI / 180.0;
                            auto tr = parse_trace_hit(sim.trace_bullet_hit(
                                me.x + std::sin(arad) * muzzle, me.y - std::cos(arad) * muzzle,
                                std::sin(arad) * speed, -std::cos(arad) * speed, my_id, 65, 250));
                            if (tr.ok && tr.hit_tank >= 0 && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank)) {
                                double turn_ticks = std::fabs(angle_diff(static_cast<double>(a), me.angle)) / 10.0;
                                double sc = turn_ticks * 2.2 + tr.ticks * 1.0 + tr.bounces * 4.0;
                                if (sc < best_bank_score && tr.ticks <= 55 && turn_ticks <= 10.0) {
                                    best_bank_score = sc;
                                    best_bank_deg = static_cast<double>(a);
                                }
                            }
                        }
                        if (best_bank_deg >= 0.0) {
                            has_aim_override = true;
                            aim_override_deg = best_bank_deg;
                            desired_thought = "寻角反弹";
                            // If already within 4 deg and safe, fire!
                            if (std::fabs(angle_diff(best_bank_deg, me.angle)) <= 4.5 && !cur_hits_friendly) {
                                want_fire = !trigger_latched;
                            }
                        }
                    }
                }
            }

            // ------------------------------------------------------------------
            // STEP 5: Choose Movement Key (Safety First, then Aim/Navigation)
            // ------------------------------------------------------------------
            auto [wp_x, wp_y] = get_next_waypoint(goal_x, goal_y);
            double nav_deg = dir_deg(wp_x - me.x, wp_y - me.y);
            double nav_diff = angle_diff(nav_deg, me.angle);

            uint8_t desired_move = 0;
            if (st.unstick_ticks > 0) {
                st.unstick_ticks--;
                desired_move = K_B | (st.unstick_dir > 0 ? K_R : K_L);
                desired_thought = "脱困转向";
            } else if (has_aim_override) {
                double adiff = angle_diff(aim_override_deg, me.angle);
                if (adiff < -4.0) desired_move |= K_L;
                else if (adiff > 4.0) desired_move |= K_R;
                // Keep slight spacing if enemy is too close
                if (enemy_dist < 1.1 * scale && me.equip_kind != "el_toro") {
                    desired_move |= K_B;
                }
            } else {
                if (chasing_crate) desired_thought = "捡取道具";
                // Smooth differential steering toward waypoint
                double abs_d = std::fabs(nav_diff);
                if (abs_d > 140.0 && std::hypot(wp_x - me.x, wp_y - me.y) < 1.6 * scale) {
                    // Reverse toward nearby waypoint behind us
                    desired_move |= K_B;
                    if (nav_diff > 0) desired_move |= K_L;
                    else desired_move |= K_R;
                } else {
                    if (nav_diff < -7.0) desired_move |= K_L;
                    else if (nav_diff > 7.0) desired_move |= K_R;
                    if (abs_d < 55.0) desired_move |= K_F;
                }
            }

            // CRITICAL 4399 QUIRK: Never press Forward for 2 ticks after firing a normal bullet!
            if (st.ticks_since_bullet_fire <= 2 || (want_fire && me.weapon == "bullet")) {
                desired_move &= ~K_F;
            }

            // Filter / override movement using exact simulator probe_plans + mine avoidance!
            auto find_plan_for_key = [&](uint8_t k) -> int {
                for (size_t i = 0; i < kPlans.size(); ++i) {
                    if (kPlans[i].first_key == k && kPlans[i].switch_tick == 99) return static_cast<int>(i);
                }
                return 0;
            };

            int desired_pi = find_plan_for_key(desired_move);
            double rad = me.angle * PI / 180.0;
            double fwd_step = (desired_move & K_F) ? (0.32 * scale) : ((desired_move & K_B) ? (-0.20 * scale) : 0.0);
            bool desired_mine_bad = mine_danger_at(me.x + std::sin(rad) * fwd_step, me.y - std::cos(rad) * fwd_step) > 15.0;

            if (plan_hits[desired_pi] < 999 || desired_mine_bad) {
                // Emergency dodge! Score all 18 plans by survival tick, then alignment to goal, minus mine danger
                desired_thought = "闪避弹幕";
                int best_p = 0;
                double best_sc = -1e18;
                for (size_t i = 0; i < kPlans.size(); ++i) {
                    uint8_t k0 = kPlans[i].first_key;
                    if ((st.ticks_since_bullet_fire <= 2 || (want_fire && me.weapon == "bullet")) && (k0 & K_F)) {
                        continue;
                    }
                    double sc = (plan_hits[i] >= 999 ? 10000.0 : plan_hits[i] * 120.0);
                    double turn = (k0 & K_R) ? 10.0 : ((k0 & K_L) ? -10.0 : 0.0);
                    double nrad = (me.angle + turn) * PI / 180.0;
                    double sd = (k0 & K_F) ? (0.32 * scale) : ((k0 & K_B) ? (-0.20 * scale) : 0.0);
                    double nx = me.x + std::sin(nrad) * sd;
                    double ny = me.y - std::cos(nrad) * sd;
                    sc -= mine_danger_at(nx, ny);
                    // Tie-break toward desired direction
                    if (k0 == desired_move) sc += 20.0;
                    sc -= std::hypot(nx - wp_x, ny - wp_y) / scale * 2.0;
                    if (sc > best_sc) {
                        best_sc = sc;
                        best_p = static_cast<int>(i);
                    }
                }
                move_key = kPlans[best_p].first_key;
                // Cancel non-urgent firing if we are in lethal bullet danger right now
                if (plan_hits[0] <= 5 && me.weapon != "laser" && me.weapon != "gatling") {
                    want_fire = false;
                }
            } else {
                move_key = desired_move;
            }

            // Final fire safety probe (for normal bullets / frag / homing): make sure firing doesn't self-kill
            if (want_fire && (me.weapon == "bullet" || me.weapon == "frag" || me.weapon == "homing")) {
                auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                    std::chrono::steady_clock::now() - t_start).count();
                if (elapsed_ms < 14) {
                    if (!is_fire_safe_probe(sim, stride, my_idx, my_id, move_key, 10)) {
                        want_fire = false;
                    }
                }
            }

            // Team chat coordination (max 64 chars, >= 5 ticks cooldown)
            if (my_team >= 0 && tick - st.last_say_tick >= 15) {
                if (!desired_say.empty()) {
                    // already prepared (e.g. mine warning)
                } else if (chasing_crate && chosen_crate_cx >= 0) {
                    desired_say = "C @(" + std::to_string(chosen_crate_cx) + "," + std::to_string(chosen_crate_cy) + ") 我去拿箱";
                } else if (nearest_enemy) {
                    int ecx = st.maze.cell_x(nearest_enemy->x);
                    int ecy = st.maze.cell_y(nearest_enemy->y);
                    desired_say = "T" + std::to_string(nearest_enemy->id) + " @(" +
                                  std::to_string(ecx) + "," + std::to_string(ecy) + ") 集火";
                }
            }
        }

        out["forward"] = (move_key & K_F) != 0;
        out["backward"] = (move_key & K_B) != 0;
        out["left"] = (move_key & K_L) != 0;
        out["right"] = (move_key & K_R) != 0;
        out["fire"] = want_fire;

        if (!desired_say.empty() && my_team >= 0 && tick - st.last_say_tick >= 5) {
            out["say"] = desired_say;
            st.last_say_tick = tick;
        }
        if (tick - st.last_thought_tick >= 5 && desired_thought != st.last_thought) {
            out["thought"] = desired_thought;
            st.last_thought = desired_thought;
            st.last_thought_tick = tick;
        }

        st.prev_fire = want_fire;
        std::cout << out.dump() << '\n' << std::flush;
    }
    return 0;
}
