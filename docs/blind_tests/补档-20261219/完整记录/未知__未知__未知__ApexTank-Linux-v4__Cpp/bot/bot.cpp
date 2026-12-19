// ApexTank v4 - Pure-4399 v4.0 Black-Box Bot (C++17 + native libtank_sim.so)
// Key v4 upgrades from v3 replay analysis:
// - Enemy velocity tracking + predictive lead aiming for moving targets
// - Exact BFS maze-path distance verification for Homing missile (eliminates homing self-kills)
// - Active BFS kiting away from nearby enemy Homing / Remote missiles
// - Simultaneous dodge-and-fire verification at post-turn angle for normal bullets (wins fast duels)
// - 110-tick self-rebound guard on normal bullets
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <limits>
#include <queue>
#include <string>
#include <unordered_map>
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
        if (dir == 0) return cy > 0 && !wall_h[cx * (h + 1) + cy];
        if (dir == 1) return cx + 1 < w && !wall_v[(cx + 1) * h + cy];
        if (dir == 2) return cy + 1 < h && !wall_h[cx * (h + 1) + (cy + 1)];
        if (dir == 3) return cx > 0 && !wall_v[cx * h + cy];
        return false;
    }

    inline int open_exits(int cx, int cy) const {
        int c = 0;
        for (int d = 0; d < 4; ++d) if (can_move(cx, cy, d)) c++;
        return c;
    }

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

    bool has_los(double x1, double y1, double x2, double y2) const {
        double dx = x2 - x1, dy = y2 - y1;
        double d = std::hypot(dx, dy);
        if (d < 1e-3) return true;
        int steps = std::max(2, static_cast<int>(std::ceil(d / (scale * 0.10))));
        int prev_cx = cell_x(x1), prev_cy = cell_y(y1);
        for (int i = 1; i <= steps; ++i) {
            double t = static_cast<double>(i) / steps;
            double px = x1 + dx * t;
            double py = y1 + dy * t;
            if (px <= half_wall || px >= w * scale - half_wall ||
                py <= half_wall || py >= h * scale - half_wall) {
                return false;
            }
            int cx = cell_x(px), cy = cell_y(py);
            if (cx != prev_cx || cy != prev_cy) {
                int dcx = cx - prev_cx, dcy = cy - prev_cy;
                if (std::abs(dcx) + std::abs(dcy) == 1) {
                    int dir = (dcy == -1) ? 0 : (dcx == 1) ? 1 : (dcy == 1) ? 2 : 3;
                    if (!can_move(prev_cx, prev_cy, dir)) return false;
                } else {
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
};

struct TankInfo {
    int id = -1;
    int list_idx = -1;
    int team = -1;
    bool alive = false;
    bool is_me = false;
    bool is_ally = false;
    bool is_enemy = false;
    bool control_locked = false;
    double x = 0.0, y = 0.0, angle = 0.0;
    double vx = 0.0, vy = 0.0;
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
    int aim_hold_ticks = 0;
    int team_focus_enemy_id = -1;
    int team_focus_tick = -100;
    int claimed_crate_cx = -1, claimed_crate_cy = -1, claimed_crate_tick = -100;
    std::unordered_map<int, std::pair<double, double>> prev_pos;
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
        aim_hold_ticks = 0;
        team_focus_enemy_id = -1;
        team_focus_tick = -100;
        claimed_crate_cx = -1;
        claimed_crate_cy = -1;
        claimed_crate_tick = -100;
        prev_pos.clear();
        mines.clear();
    }
};

struct TraceHit {
    bool ok = false;
    int hit_tank = -1;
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
};

const std::array<Plan, 24> kPlans = {{
    {0,           0,           99},
    {K_F,         K_F,         99},
    {K_B,         K_B,         99},
    {K_L,         K_L,         99},
    {K_R,         K_R,         99},
    {K_F | K_L,   K_F | K_L,   99},
    {K_F | K_R,   K_F | K_R,   99},
    {K_B | K_L,   K_B | K_L,   99},
    {K_B | K_R,   K_B | K_R,   99},
    {K_L,         K_F,          3},
    {K_R,         K_F,          3},
    {K_L,         K_B,          3},
    {K_R,         K_B,          3},
    {K_L,         K_F,          6},
    {K_R,         K_F,          6},
    {K_L,         K_F,          9},
    {K_R,         K_F,          9},
    {K_F,         K_B,          3},
    {K_B,         K_F,          3},
    {K_F | K_L,   K_F,          4},
    {K_F | K_R,   K_F,          4},
    {K_B | K_L,   K_B,          4},
    {K_B | K_R,   K_B,          4},
    {K_B,         K_F | K_R,    4},
}};

std::vector<int> run_probe_plans(
    const tank_sim::SimClient& sim,
    int stride,
    int my_idx,
    int my_id,
    int horizon) {
    const int nplans = static_cast<int>(kPlans.size());
    std::vector<uint8_t> packed(nplans * horizon * stride, 0);
    for (int p = 0; p < nplans; ++p) {
        for (int t = 0; t < horizon; ++t) {
            uint8_t k = (t < kPlans[p].switch_tick) ? kPlans[p].first_key : kPlans[p].second_key;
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

bool is_fire_safe_probe(
    const tank_sim::SimClient& sim,
    int stride,
    int my_idx,
    int my_id,
    uint8_t move_key,
    int horizon) {
    const int nplans = 5;
    std::vector<uint8_t> packed(nplans * horizon * stride, 0);
    uint8_t follow[5] = {
        static_cast<uint8_t>(move_key & ~K_F),
        0,
        K_B,
        static_cast<uint8_t>(K_B | K_L),
        static_cast<uint8_t>(K_B | K_R)
    };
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
            return true;
        }
    }
    return false;
}

struct LaserHit {
    bool hits_enemy = false;
    bool hits_friendly = false;
    int ticks = 999;
    int bounces = 0;
};

LaserHit eval_laser_exact(
    const tank_sim::SimClient& sim,
    double mx, double my, double angle_deg,
    int my_id, int my_team,
    const std::vector<TankInfo>& tanks,
    double scale) {
    LaserHit lh;
    double rad = angle_deg * PI / 180.0;
    double muzzle = 0.28125 * scale;
    double speed = 0.09 * scale;
    auto tr = parse_trace_hit(sim.trace_bullet_hit(
        mx + std::sin(rad) * muzzle, my - std::cos(rad) * muzzle,
        std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 124, 250));
    if (!tr.ok) return lh;
    lh.ticks = tr.ticks;
    lh.bounces = tr.bounces;

    auto is_ally = [&](int tid) -> bool {
        if (my_team < 0) return false;
        for (const auto& t : tanks) if (t.id == tid && t.is_ally) return true;
        return false;
    };

    if (tr.hit_tank == my_id || is_ally(tr.hit_tank)) {
        lh.hits_friendly = true;
        return lh;
    }
    if (tr.hit_tank >= 0) {
        lh.hits_enemy = true;
        return lh;
    }
    if (tr.hit_shield) {
        double best_d = 1e9;
        int shield_owner = -1;
        for (const auto& t : tanks) {
            if (!t.alive || t.equip_kind != "shield") continue;
            double d = std::hypot(t.x - tr.end_x, t.y - tr.end_y);
            if (d < best_d) {
                best_d = d;
                shield_owner = t.id;
            }
        }
        if (shield_owner >= 0 && shield_owner != my_id && !is_ally(shield_owner) && best_d < 1.2 * scale) {
            lh.hits_enemy = true;
        }
    }
    return lh;
}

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
        if (proj <= 0.0) continue;
        double perp = std::fabs(dx * (-fy) + dy * fx);
        double max_bend = std::min(1.2 * scale, (proj * proj) / (2.0 * 13.0 * scale));
        if (t.is_ally) {
            if (perp < 0.50 * scale + max_bend * 0.6) return false;
        } else {
            if (perp < 0.28 * scale + max_bend * 0.7 && dist < 8.5 * scale) {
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

        if (obs.contains("maze") && obs["maze"].is_object()) {
            st.maze.build(round, obs["maze"]);
        }
        double scale = st.maze.scale;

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
                auto it = st.prev_pos.find(ti.id);
                if (it != st.prev_pos.end()) {
                    ti.vx = ti.x - it->second.first;
                    ti.vy = ti.y - it->second.second;
                }
                st.prev_pos[ti.id] = {ti.x, ti.y};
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

        bool trigger_latched = false;
        bool gatling_active = false;
        int gatling_shots_left = 0;
        bool gatling_spinning = false;
        bool has_my_frag = false;
        double frag_x = 0, frag_y = 0;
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
            if (my_team >= 0 && t.team == my_team) t.is_ally = true;
            else t.is_enemy = true;
        }

        if (my_idx < 0 || !tanks[my_idx].alive) {
            st.prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        const auto& me = tanks[my_idx];
        const int stride = static_cast<int>(tanks.size());

        auto is_tank_ally = [&](int tid) -> bool {
            if (my_team < 0) return false;
            for (const auto& t : tanks) if (t.id == tid && t.is_ally) return true;
            return false;
        };

        bool my_laser_active = false;
        if (obs.contains("lasers") && obs["lasers"].is_array()) {
            for (const auto& ls : obs["lasers"]) {
                if (ls.value("owner", -1) == my_id) { my_laser_active = true; break; }
            }
        }

        // Track mines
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
                if (!found) st.mines.push_back({mx, my, owner, tick, armed, dd});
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

        // Parse team_msgs
        if (obs.contains("team_msgs") && obs["team_msgs"].is_array()) {
            for (const auto& tm : obs["team_msgs"]) {
                std::string txt = tm.value("text", "");
                int ttick = tm.value("tick", tick);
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

        sim.load_obs(line);
        if (!st.warmed_up) {
            sim.trace_bullet_hit(me.x, me.y, 0.0, -0.09 * scale, my_id, 5, 250);
            st.warmed_up = true;
        }

        if (tick > 2 && !me.control_locked) {
            if (std::hypot(me.x - st.last_x, me.y - st.last_y) < 0.015 * scale) st.stuck_ticks++;
            else st.stuck_ticks = 0;
        } else {
            st.stuck_ticks = 0;
        }
        st.last_x = me.x;
        st.last_y = me.y;
        if (st.stuck_ticks >= 7 && st.unstick_ticks == 0) {
            st.unstick_ticks = 5;
            st.unstick_dir = (tick % 2 == 0) ? 1 : -1;
            st.stuck_ticks = 0;
        }

        int my_cx = st.maze.cell_x(me.x);
        int my_cy = st.maze.cell_y(me.y);
        std::vector<int> bfs_dist, bfs_parent;
        st.maze.bfs_from(my_cx, my_cy, bfs_dist, bfs_parent);

        const TankInfo* nearest_enemy = nullptr;
        double best_enemy_score = 1e18;
        int alive_enemies = 0;
        for (const auto& t : tanks) {
            if (t.alive && t.is_enemy) alive_enemies++;
        }
        for (const auto& t : tanks) {
            if (!t.alive || !t.is_enemy) continue;
            int ecx = st.maze.cell_x(t.x), ecy = st.maze.cell_y(t.y);
            int md = bfs_dist[st.maze.cell_id(ecx, ecy)];
            double eu = std::hypot(t.x - me.x, t.y - me.y) / scale;
            double sc = md * 1.0 + eu * 0.25;
            if (my_team >= 0 && t.id == st.team_focus_enemy_id && tick - st.team_focus_tick < 45) {
                sc -= 1.5;
            }
            if (t.control_locked) sc -= 1.8;
            if (my_team < 0 && alive_enemies >= 2) {
                int neighbors = 0;
                for (const auto& o : tanks) {
                    if (o.alive && o.is_enemy && o.id != t.id &&
                        std::hypot(o.x - t.x, o.y - t.y) < 2.2 * scale) {
                        neighbors++;
                    }
                }
                sc += neighbors * 0.9;
            }
            if (sc < best_enemy_score) {
                best_enemy_score = sc;
                nearest_enemy = &t;
            }
        }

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
            double wx = (next_cell % st.maze.w + 0.5) * scale;
            double wy = (next_cell / st.maze.w + 0.5) * scale;
            if (prev_cell != next_cell) {
                double px = (prev_cell % st.maze.w + 0.5) * scale;
                double py = (prev_cell / st.maze.w + 0.5) * scale;
                if (st.maze.has_los(me.x, me.y, px, py)) return {px, py};
            }
            return {wx, wy};
        };

        // ------------------------------------------------------------------
        // SPECIAL CASE 1: Controlling Remote Missile
        // ------------------------------------------------------------------
        if (has_my_rc) {
            uint8_t rc_key = 0;
            double vel_deg = (std::hypot(rc_vx, rc_vy) > 1e-3) ? dir_deg(rc_vx, rc_vy) : rc_angle;
            bool avoiding_friendly = false;
            for (const auto& t : tanks) {
                if (!t.alive || (!t.is_me && !t.is_ally)) continue;
                double d = std::hypot(t.x - rc_x, t.y - rc_y);
                if (d < 1.15 * scale) {
                    double to_f = dir_deg(t.x - rc_x, t.y - rc_y);
                    double ad = angle_diff(to_f, vel_deg);
                    if (std::fabs(ad) < 65.0) {
                        rc_key = (ad >= 0.0) ? K_L : K_R;
                        avoiding_friendly = true;
                        break;
                    }
                }
            }
            if (!avoiding_friendly && nearest_enemy) {
                int rcx = st.maze.cell_x(rc_x), rcy = st.maze.cell_y(rc_y);
                std::vector<int> rdist, rpar;
                st.maze.bfs_from(rcx, rcy, rdist, rpar);
                int ecx = st.maze.cell_x(nearest_enemy->x), ecy = st.maze.cell_y(nearest_enemy->y);
                double wx = nearest_enemy->x, wy = nearest_enemy->y;
                if (!(rcx == ecx && rcy == ecy) && !st.maze.has_los(rc_x, rc_y, wx, wy)) {
                    int cur = st.maze.cell_id(ecx, ecy);
                    int start = st.maze.cell_id(rcx, rcy);
                    if (rdist[cur] < 999999) {
                        int nxt = cur, prev_c = cur, g = 0;
                        while (cur != start && rpar[cur] != -1 && g++ < 500) {
                            prev_c = nxt;
                            nxt = cur;
                            cur = rpar[cur];
                        }
                        wx = (nxt % st.maze.w + 0.5) * scale;
                        wy = (nxt / st.maze.w + 0.5) * scale;
                        if (prev_c != nxt) {
                            double px = (prev_c % st.maze.w + 0.5) * scale;
                            double py = (prev_c / st.maze.w + 0.5) * scale;
                            if (st.maze.has_los(rc_x, rc_y, px, py)) { wx = px; wy = py; }
                        }
                    }
                }
                double want_deg = dir_deg(wx - rc_x, wy - rc_y);
                double eff_deg = vel_deg + 0.35 * angle_diff(rc_angle, vel_deg);
                double diff = angle_diff(want_deg, eff_deg);
                if (diff < -6.0) rc_key = K_L;
                else if (diff > 6.0) rc_key = K_R;
            }
            out["left"] = (rc_key & K_L) != 0;
            out["right"] = (rc_key & K_R) != 0;
            if (tick - st.last_thought_tick >= 5 && st.last_thought != "遥控导引") {
                out["thought"] = "遥控导引";
                st.last_thought = "遥控导引";
                st.last_thought_tick = tick;
            }
            st.prev_fire = false;
            std::cout << out.dump() << '\n' << std::flush;
            continue;
        }

        // ------------------------------------------------------------------
        // STEP 1: Exact Survival Probing (24 plans) + Enemy Aimers/Hazards
        // ------------------------------------------------------------------
        bool has_threats = !obs["bullets"].empty() || !obs["projectiles"].empty() ||
                           !obs["lasers"].empty() || !obs["death_rays"].empty() || !obs["mines"].empty();
        int probe_horizon = (stride >= 6) ? 16 : 24;
        std::vector<int> plan_hits(kPlans.size(), 999);
        if (has_threats) {
            plan_hits = run_probe_plans(sim, stride, my_idx, my_id, probe_horizon);
        }
        bool hold_dies = (plan_hits[0] < 999);

        // Detect chasing enemy homing/remote missiles for active BFS kiting!
        bool kiting_missile = false;
        double threat_missile_x = 0.0, threat_missile_y = 0.0;
        double min_missile_d = 1e9;
        if (obs.contains("projectiles") && obs["projectiles"].is_array()) {
            for (const auto& pr : obs["projectiles"]) {
                std::string pk = pr.value("kind", "");
                if (pk == "homing" || pk == "remote") {
                    int owner = pr.value("owner", -1);
                    bool locked = pr.value("locked", false);
                    int target = pr.contains("target") && !pr["target"].is_null() ? pr["target"].get<int>() : -1;
                    // Danger if enemy remote, OR any locked homing targeting us, OR close enemy homing
                    bool is_danger = (pk == "remote" && owner != my_id && !is_tank_ally(owner)) ||
                                     (pk == "homing" && (target == my_id || (owner != my_id && !is_tank_ally(owner))));
                    if (is_danger) {
                        double px = pr.value("x", 0.0), py = pr.value("y", 0.0);
                        double d = std::hypot(px - me.x, py - me.y);
                        if (d < 3.0 * scale && d < min_missile_d) {
                            min_missile_d = d;
                            threat_missile_x = px;
                            threat_missile_y = py;
                            kiting_missile = true;
                        }
                    }
                }
            }
        }

        auto aimer_danger_at = [&](double px, double py) -> double {
            double pen = 0.0;
            if (!obs.contains("aimers") || !obs["aimers"].is_array()) return 0.0;
            for (const auto& am : obs["aimers"]) {
                int owner = am.value("owner", -1);
                if (owner == my_id || is_tank_ally(owner)) continue;
                if (!am.contains("points") || !am["points"].is_array()) continue;
                const auto& pts = am["points"];
                for (size_t i = 0; i + 1 < pts.size(); ++i) {
                    double x1 = pts[i][0].get<double>(), y1 = pts[i][1].get<double>();
                    double x2 = pts[i + 1][0].get<double>(), y2 = pts[i + 1][1].get<double>();
                    double d = dist_pt_seg(px, py, x1, y1, x2, y2);
                    if (d < 0.55 * scale) {
                        pen += (0.55 * scale - d) / scale * 250.0;
                    }
                }
            }
            return pen;
        };

        auto hazard_danger_at = [&](double px, double py) -> double {
            double pen = aimer_danger_at(px, py);
            for (const auto& rm : st.mines) {
                double d = std::hypot(px - rm.x, py - rm.y);
                double safe_r = rm.armed ? (1.4 * scale) : (0.62 * scale);
                if (d < safe_r) {
                    pen += (safe_r - d) / scale * (rm.armed ? 160.0 : 75.0);
                }
            }
            if (kiting_missile) {
                double d = std::hypot(px - threat_missile_x, py - threat_missile_y);
                if (d < 3.0 * scale) pen += (3.0 * scale - d) / scale * 65.0;
            }
            if (obs.contains("bullets") && obs["bullets"].is_array()) {
                for (const auto& b : obs["bullets"]) {
                    double bx = b.value("x", 0.0), by = b.value("y", 0.0);
                    double bvx = b.value("vx", 0.0), bvy = b.value("vy", 0.0);
                    double d = dist_pt_seg(px, py, bx, by, bx + bvx * 10.0, by + bvy * 10.0);
                    if (d < 0.45 * scale) {
                        pen += (0.45 * scale - d) / scale * 18.0;
                    }
                }
            }
            return pen;
        };

        bool in_aimer_danger = aimer_danger_at(me.x, me.y) > 5.0;

        // ------------------------------------------------------------------
        // STEP 2: Aftermath Survival Mode
        // ------------------------------------------------------------------
        std::string desired_thought = "接敌推进";
        std::string desired_say = "";
        bool want_fire = false;
        uint8_t move_key = 0;

        if (phase == "aftermath" || alive_enemies == 0) {
            desired_thought = "残局保命";
            int chosen = 0;
            double best_s = -1e18;
            for (size_t i = 0; i < kPlans.size(); ++i) {
                double sc = (plan_hits[i] >= 999 ? 10000.0 : plan_hits[i] * 120.0);
                uint8_t k0 = kPlans[i].first_key;
                double turn = (k0 & K_R) ? 10.0 : ((k0 & K_L) ? -10.0 : 0.0);
                double nrad = (me.angle + turn) * PI / 180.0;
                double sd = (k0 & K_F) ? (0.32 * scale) : ((k0 & K_B) ? (-0.20 * scale) : 0.0);
                sc -= hazard_danger_at(me.x + std::sin(nrad) * sd, me.y - std::cos(nrad) * sd);
                if (i == 0 && plan_hits[0] >= 999 && hazard_danger_at(me.x, me.y) < 1.0) sc += 5.0;
                if (sc > best_s) { best_s = sc; chosen = static_cast<int>(i); }
            }
            move_key = kPlans[chosen].first_key;
            want_fire = false;
        } else {
            // ------------------------------------------------------------------
            // STEP 3: Tactical Goal (Missile Kite vs Crate vs Enemy)
            // ------------------------------------------------------------------
            double goal_x = nearest_enemy->x;
            double goal_y = nearest_enemy->y;
            bool chasing_crate = false;
            int chosen_crate_cx = -1, chosen_crate_cy = -1;

            if (kiting_missile) {
                // Pick the open adjacent cell that maximizes distance from threat missile!
                static constexpr int dx4[4] = {0, 1, 0, -1};
                static constexpr int dy4[4] = {-1, 0, 1, 0};
                double best_kd = -1.0;
                for (int d = 0; d < 4; ++d) {
                    if (!st.maze.can_move(my_cx, my_cy, d)) continue;
                    double cx = (my_cx + dx4[d] + 0.5) * scale;
                    double cy = (my_cy + dy4[d] + 0.5) * scale;
                    double kd = std::hypot(cx - threat_missile_x, cy - threat_missile_y);
                    if (kd > best_kd) {
                        best_kd = kd;
                        goal_x = cx;
                        goal_y = cy;
                    }
                }
                desired_thought = "风筝导弹";
            } else if (obs.contains("crates") && obs["crates"].is_array() && !obs["crates"].empty()) {
                bool want_weapon_crate = (me.weapon == "bullet");
                bool want_equip_crate = me.equip_kind.empty();
                double best_crate_sc = 1e18;
                int max_crate_d = (mode == "brawl" || alive_enemies >= 2) ? 9 : 7;
                for (const auto& cr : obs["crates"]) {
                    bool is_equip = cr.contains("equip") && !cr["equip"].is_null();
                    bool is_weapon = cr.contains("weapon") && !cr["weapon"].is_null();
                    if (is_weapon && !want_weapon_crate) continue;
                    if (is_equip && !want_equip_crate) continue;
                    if (is_equip && cr["equip"].get<std::string>() == "el_toro" && me.weapon != "bullet") continue;

                    double cx = cr.value("x", 0.0), cy = cr.value("y", 0.0);
                    int ccx = st.maze.cell_x(cx), ccy = st.maze.cell_y(cy);
                    int d = bfs_dist[st.maze.cell_id(ccx, ccy)];
                    if (d >= 999999 || d > max_crate_d) continue;
                    if (my_team >= 0 && ccx == st.claimed_crate_cx && ccy == st.claimed_crate_cy &&
                        tick - st.claimed_crate_tick < 35 && d > 1) {
                        continue;
                    }
                    double sc = d + std::hypot(cx - me.x, cy - me.y) / (scale * 4.0);
                    if (sc < best_crate_sc) {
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
            // STEP 4: Weapon-Specific Aiming & Firing
            // ------------------------------------------------------------------
            bool has_aim_override = false;
            double aim_override_deg = me.angle;
            double enemy_dist = std::hypot(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
            bool enemy_los = st.maze.has_los(me.x, me.y, nearest_enemy->x, nearest_enemy->y);

            // Predictive lead point for moving target
            double lead_t = std::min(12.0, enemy_dist / std::max(1.0, 0.09 * scale));
            double lead_x = nearest_enemy->x + nearest_enemy->vx * lead_t * 0.65;
            double lead_y = nearest_enemy->y + nearest_enemy->vy * lead_t * 0.65;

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

            // 4A. Manual Frag Detonation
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
                bool self_exposed = (self_d < 2.3 * scale && st.maze.has_los(frag_x, frag_y, me.x, me.y));
                bool ally_exposed = false;
                for (const auto& t : tanks) {
                    if (!t.alive || !t.is_ally) continue;
                    if (std::hypot(t.x - frag_x, t.y - frag_y) < 2.3 * scale &&
                        st.maze.has_los(frag_x, frag_y, t.x, t.y)) {
                        ally_exposed = true;
                        break;
                    }
                }
                if (!self_exposed && !ally_exposed && e_los && best_e_d < 1.9 * scale) {
                    want_fire = !st.prev_fire;
                    desired_thought = "破片引爆";
                }
            }
            // 4B. Laser
            else if (me.weapon == "laser" && !my_laser_active) {
                LaserHit cur_lh = eval_laser_exact(sim, me.x, me.y, me.angle, my_id, my_team, tanks, scale);
                if (cur_lh.hits_enemy && !cur_lh.hits_friendly) {
                    want_fire = !st.prev_fire;
                    desired_thought = "激光狙杀";
                } else {
                    auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                        std::chrono::steady_clock::now() - t_start).count();
                    if (elapsed_ms < 10) {
                        double best_deg = -1.0;
                        double best_cost = 1e9;
                        for (int a = 0; a < 360; a += 10) {
                            LaserHit lh = eval_laser_exact(sim, me.x, me.y, static_cast<double>(a), my_id, my_team, tanks, scale);
                            if (lh.hits_enemy && !lh.hits_friendly) {
                                double turn = std::fabs(angle_diff(static_cast<double>(a), me.angle));
                                double cost = turn * 2.5 + lh.ticks * 0.5 + lh.bounces * 3.0;
                                if (cost < best_cost && turn <= 120.0) {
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
            }
            // 4C. Death Ray
            else if (me.weapon == "death_ray") {
                double direct_deg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                bool safe_to_lock = (!hold_dies) && (plan_hits[0] >= 999) && !in_aimer_danger && !kiting_missile;
                if (safe_to_lock && evaluate_death_ray(me.x, me.y, me.angle, tanks, scale)) {
                    want_fire = !st.prev_fire;
                    desired_thought = "死光齐射";
                } else if (safe_to_lock && enemy_dist < 8.0 * scale) {
                    has_aim_override = true;
                    aim_override_deg = direct_deg;
                    desired_thought = "死光锁定";
                }
            }
            // 4D. Gatling
            else if (me.weapon == "gatling") {
                bool cone_clear = true;
                for (double da : {-7.0, 0.0, 7.0}) {
                    double r = (me.angle + da) * PI / 180.0;
                    if (!st.maze.has_los(me.x, me.y, me.x + std::sin(r) * (1.25 * scale), me.y - std::cos(r) * (1.25 * scale))) {
                        cone_clear = false;
                        break;
                    }
                }
                if (gatling_active || gatling_spinning) {
                    if (gatling_shots_left > 0 && !hold_dies && !in_aimer_danger && cone_clear &&
                        !ally_in_cone(me.angle, 3.5 * scale, 20.0)) {
                        want_fire = true;
                        desired_thought = "加特林扫";
                        if (enemy_los) {
                            has_aim_override = true;
                            aim_override_deg = dir_deg(lead_x - me.x, lead_y - me.y);
                        }
                    } else {
                        want_fire = false;
                        desired_thought = "收枪避险";
                    }
                } else {
                    double edeg = dir_deg(lead_x - me.x, lead_y - me.y);
                    double diff = std::fabs(angle_diff(edeg, me.angle));
                    if (cone_clear && !hold_dies && enemy_los && enemy_dist < 4.5 * scale && enemy_dist > 0.9 * scale &&
                        diff < 20.0 && !ally_in_cone(me.angle, enemy_dist, 20.0)) {
                        want_fire = true;
                        desired_thought = "加特林预";
                    } else if (enemy_los && enemy_dist < 5.0 * scale) {
                        has_aim_override = true;
                        aim_override_deg = edeg;
                        desired_thought = "加特林瞄";
                    }
                }
            }
            // 4E. Frag Launcher
            else if (me.weapon == "frag" && !has_my_frag) {
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                auto tr = parse_trace_hit(sim.trace_bullet_hit(
                    me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                    std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 55, 250));
                bool hits_enemy = (tr.ok && tr.hit_tank >= 0 && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank));
                bool wall_too_close = !st.maze.has_los(me.x, me.y, me.x + std::sin(rad) * (0.85 * scale), me.y - std::cos(rad) * (0.85 * scale));
                bool safe_dist = (enemy_dist > 1.75 * scale) && !wall_too_close;
                if (safe_dist && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank) &&
                    (hits_enemy || (enemy_los && std::fabs(angle_diff(dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y), me.angle)) < 10.0 && !ally_in_cone(me.angle, enemy_dist, 18.0)))) {
                    want_fire = !st.prev_fire;
                    desired_thought = "发射破片";
                }
            }
            // 4F. Homing Missile (EXACT BFS maze-path distance verification at tick 50!)
            else if (me.weapon == "homing") {
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                auto tr = parse_trace_hit(sim.trace_bullet_hit(
                    me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                    std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 50, 250));
                if (tr.ok && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank)) {
                    bool direct_hit_enemy = (tr.hit_tank >= 0 && tr.hit_tank != my_id);
                    if (direct_hit_enemy) {
                        want_fire = !st.prev_fire;
                        desired_thought = "追踪直击";
                    } else {
                        // Compute exact BFS from 50-tick landing cell!
                        int end_cx = st.maze.cell_x(tr.end_x);
                        int end_cy = st.maze.cell_y(tr.end_y);
                        std::vector<int> hdist, hpar;
                        st.maze.bfs_from(end_cx, end_cy, hdist, hpar);
                        int md_friendly = hdist[st.maze.cell_id(my_cx, my_cy)];
                        for (const auto& t : tanks) {
                            if (t.alive && t.is_ally) {
                                md_friendly = std::min(md_friendly, hdist[st.maze.cell_id(st.maze.cell_x(t.x), st.maze.cell_y(t.y))]);
                            }
                        }
                        int md_enemy = 999999;
                        for (const auto& t : tanks) {
                            if (t.alive && t.is_enemy) {
                                md_enemy = std::min(md_enemy, hdist[st.maze.cell_id(st.maze.cell_x(t.x), st.maze.cell_y(t.y))]);
                            }
                        }
                        if (md_enemy + 1 < md_friendly && md_friendly >= 2 && !ally_in_cone(me.angle, 2.5 * scale, 18.0)) {
                            want_fire = !st.prev_fire;
                            desired_thought = "追踪发射";
                        }
                    }
                }
            }
            // 4G. Remote Missile Launch
            else if (me.weapon == "remote" && !has_my_rc) {
                bool safe_stationary = (!hold_dies) && (plan_hits[0] >= 999) && !in_aimer_danger && !kiting_missile && (hazard_danger_at(me.x, me.y) < 12.0);
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;
                bool front_clear = st.maze.has_los(me.x, me.y, me.x + std::sin(rad) * (0.85 * scale), me.y - std::cos(rad) * (0.85 * scale));
                if (safe_stationary && front_clear && enemy_dist > 1.2 * scale) {
                    auto tr = parse_trace_hit(sim.trace_bullet_hit(
                        me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                        std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 20, 250));
                    if (tr.ok && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank)) {
                        want_fire = !st.prev_fire;
                        desired_thought = "发射遥控";
                    }
                }
            }
            // 4H. Mine
            else if (me.weapon == "mine" && me.mines_left > 0) {
                bool near_existing = false;
                for (const auto& rm : st.mines) {
                    if (std::hypot(me.x - rm.x, me.y - rm.y) < 0.75 * scale) {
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
                int exits = st.maze.open_exits(my_cx, my_cy);
                double rad = me.angle * PI / 180.0;
                bool fwd_clear = st.maze.has_los(me.x, me.y, me.x + std::sin(rad) * (0.65 * scale), me.y - std::cos(rad) * (0.65 * scale));
                if (!near_existing && !ally_behind && exits >= 2 && fwd_clear) {
                    want_fire = !st.prev_fire;
                    desired_thought = "路口布雷";
                    if (my_team >= 0 && tick - st.last_say_tick >= 6) {
                        desired_say = "M @(" + std::to_string(my_cx) + "," + std::to_string(my_cy) + ") 雷区慎入";
                    }
                }
            }
            // 4I. El Toro Equipment
            else if (me.weapon == "bullet" && me.equip_kind == "el_toro" && me.toro_phase == "ready") {
                double edeg = dir_deg(nearest_enemy->x - me.x, nearest_enemy->y - me.y);
                double diff = std::fabs(angle_diff(edeg, me.angle));
                if (enemy_los && enemy_dist < 3.5 * scale && diff < 12.0 &&
                    !ally_in_cone(me.angle, enemy_dist, 22.0)) {
                    want_fire = !st.prev_fire;
                    desired_thought = "蛮牛冲锋";
                } else if (enemy_los && enemy_dist < 4.2 * scale) {
                    has_aim_override = true;
                    aim_override_deg = edeg;
                    desired_thought = "蛮牛蓄势";
                }
            }
            // 4J. Normal Bullet (exact current + predictive lead + 36-angle bank sweep)
            else if (me.weapon == "bullet") {
                bool can_shoot_slot = (me.live_bullets < me.max_bullets);
                double rad = me.angle * PI / 180.0;
                double muzzle = 0.28125 * scale;
                double speed = 0.09 * scale;

                TraceHit cur_tr;
                if (can_shoot_slot) {
                    cur_tr = parse_trace_hit(sim.trace_bullet_hit(
                        me.x + std::sin(rad) * muzzle, me.y - std::cos(rad) * muzzle,
                        std::sin(rad) * speed, -std::cos(rad) * speed, my_id, 110, 250));
                }

                bool cur_hits_enemy = cur_tr.ok && cur_tr.hit_tank >= 0 && cur_tr.hit_tank != my_id && !is_tank_ally(cur_tr.hit_tank);
                bool cur_hits_friendly = cur_tr.ok && (cur_tr.hit_tank == my_id || is_tank_ally(cur_tr.hit_tank));

                // Predictive direct lead shot when enemy is moving across open LOS
                double lead_deg = dir_deg(lead_x - me.x, lead_y - me.y);
                bool lead_aligned = enemy_los && enemy_dist < 3.8 * scale &&
                                    std::fabs(angle_diff(lead_deg, me.angle)) <= 6.5 &&
                                    !cur_hits_friendly && !ally_in_cone(me.angle, enemy_dist, 16.0);

                if (can_shoot_slot && ((cur_hits_enemy && !cur_hits_friendly && cur_tr.ticks <= 78) || lead_aligned)) {
                    want_fire = !trigger_latched;
                    desired_thought = cur_hits_enemy ? ((cur_tr.bounces > 0) ? "反弹狙击" : "直瞄开火") : "预判狙击";
                } else if (can_shoot_slot) {
                    auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                        std::chrono::steady_clock::now() - t_start).count();
                    if (elapsed_ms < 8 && !hold_dies && !in_aimer_danger) {
                        double best_bank_deg = -1.0;
                        double best_bank_score = 1e9;
                        for (int a = 0; a < 360; a += 10) {
                            double arad = a * PI / 180.0;
                            auto tr = parse_trace_hit(sim.trace_bullet_hit(
                                me.x + std::sin(arad) * muzzle, me.y - std::cos(arad) * muzzle,
                                std::sin(arad) * speed, -std::cos(arad) * speed, my_id, 65, 250));
                            if (tr.ok && tr.hit_tank >= 0 && tr.hit_tank != my_id && !is_tank_ally(tr.hit_tank)) {
                                double turn_ticks = std::fabs(angle_diff(static_cast<double>(a), me.angle)) / 10.0;
                                double sc = turn_ticks * 2.0 + tr.ticks * 1.0 + tr.bounces * 4.0;
                                if (sc < best_bank_score && tr.ticks <= 58 && turn_ticks <= 8.0) {
                                    best_bank_score = sc;
                                    best_bank_deg = static_cast<double>(a);
                                }
                            }
                        }
                        if (best_bank_deg >= 0.0) {
                            has_aim_override = true;
                            aim_override_deg = best_bank_deg;
                            desired_thought = "寻角反弹";
                            if (std::fabs(angle_diff(best_bank_deg, me.angle)) <= 5.5 && !cur_hits_friendly) {
                                want_fire = !trigger_latched;
                            }
                        }
                    }
                }
            }

            // ------------------------------------------------------------------
            // STEP 5: Choose Movement Key
            // ------------------------------------------------------------------
            auto [wp_x, wp_y] = get_next_waypoint(goal_x, goal_y);
            double nav_deg = dir_deg(wp_x - me.x, wp_y - me.y);
            double nav_diff = angle_diff(nav_deg, me.angle);

            uint8_t desired_move = 0;
            if (st.unstick_ticks > 0) {
                st.unstick_ticks--;
                desired_move = K_B | (st.unstick_dir > 0 ? K_R : K_L);
                desired_thought = "脱困转向";
                st.aim_hold_ticks = 0;
            } else if (has_aim_override && st.aim_hold_ticks < 6 && !kiting_missile) {
                st.aim_hold_ticks++;
                double adiff = angle_diff(aim_override_deg, me.angle);
                if (adiff < -5.5) desired_move |= K_L;
                else if (adiff > 5.5) desired_move |= K_R;
                if (enemy_los && enemy_dist < 2.2 * scale && me.equip_kind != "el_toro") {
                    desired_move |= K_B;
                }
            } else {
                st.aim_hold_ticks = 0;
                if (chasing_crate) desired_thought = "捡取道具";
                double abs_d = std::fabs(nav_diff);
                if (abs_d > 140.0 && std::hypot(wp_x - me.x, wp_y - me.y) < 1.6 * scale) {
                    desired_move |= K_B;
                    if (nav_diff > 5.5) desired_move |= K_L;
                    else if (nav_diff < -5.5) desired_move |= K_R;
                } else {
                    if (nav_diff < -6.0) desired_move |= K_L;
                    else if (nav_diff > 6.0) desired_move |= K_R;
                    if (abs_d < 55.0) desired_move |= K_F;
                }
            }

            if (want_fire && me.weapon != "gatling" && me.weapon != "mine") {
                desired_move &= ~(K_L | K_R);
            }
            if (want_fire && me.weapon == "mine") {
                desired_move = (desired_move & ~K_B) | K_F;
            }
            if (st.ticks_since_bullet_fire <= 2 || (want_fire && me.weapon == "bullet") ||
                (me.weapon == "gatling" && (want_fire || gatling_active))) {
                desired_move &= ~K_F;
                if (me.weapon == "gatling" && (want_fire || gatling_active) && enemy_dist < 2.8 * scale) {
                    desired_move |= K_B;
                }
            }

            auto find_plan_for_key = [&](uint8_t k) -> int {
                for (size_t i = 0; i < kPlans.size(); ++i) {
                    if (kPlans[i].first_key == k && kPlans[i].switch_tick == 99) return static_cast<int>(i);
                }
                return 0;
            };

            int desired_pi = find_plan_for_key(desired_move);
            double rad = me.angle * PI / 180.0;
            double fwd_step = (desired_move & K_F) ? (0.32 * scale) : ((desired_move & K_B) ? (-0.20 * scale) : 0.0);
            double desired_haz = hazard_danger_at(me.x + std::sin(rad) * fwd_step, me.y - std::cos(rad) * fwd_step);

            if (plan_hits[desired_pi] < 999 || desired_haz > 18.0 || in_aimer_danger) {
                desired_thought = in_aimer_danger ? "躲避激光" : "闪避弹幕";
                int best_p = 0;
                double best_sc = -1e18;
                for (size_t i = 0; i < kPlans.size(); ++i) {
                    uint8_t k0 = kPlans[i].first_key;
                    if ((st.ticks_since_bullet_fire <= 2 || (want_fire && me.weapon == "bullet")) && (k0 & K_F)) {
                        continue;
                    }
                    double sc = (plan_hits[i] >= 999 ? 10000.0 : plan_hits[i] * 140.0);
                    double turn = (k0 & K_R) ? 10.0 : ((k0 & K_L) ? -10.0 : 0.0);
                    double nrad = (me.angle + turn) * PI / 180.0;
                    double sd = (k0 & K_F) ? (0.32 * scale) : ((k0 & K_B) ? (-0.20 * scale) : 0.0);
                    double nx = me.x + std::sin(nrad) * sd;
                    double ny = me.y - std::cos(nrad) * sd;
                    sc -= hazard_danger_at(nx, ny);
                    if (k0 == desired_move) sc += 15.0;
                    sc -= std::hypot(nx - wp_x, ny - wp_y) / scale * 2.0;
                    if (sc > best_sc) {
                        best_sc = sc;
                        best_p = static_cast<int>(i);
                    }
                }
                move_key = kPlans[best_p].first_key;
                if ((move_key & (K_L | K_R)) && me.weapon != "gatling") {
                    if (me.weapon == "bullet" && me.live_bullets < me.max_bullets && !trigger_latched) {
                        // Check if post-turn angle still hits an enemy safely!
                        double post_ang = norm_deg(me.angle + ((move_key & K_R) ? 10.0 : -10.0));
                        double prad = post_ang * PI / 180.0;
                        double muzzle = 0.28125 * scale;
                        double speed = 0.09 * scale;
                        auto ptr = parse_trace_hit(sim.trace_bullet_hit(
                            me.x + std::sin(prad) * muzzle, me.y - std::cos(prad) * muzzle,
                            std::sin(prad) * speed, -std::cos(prad) * speed, my_id, 90, 250));
                        if (!(ptr.ok && ptr.hit_tank >= 0 && ptr.hit_tank != my_id && !is_tank_ally(ptr.hit_tank) && ptr.ticks <= 65)) {
                            want_fire = false;
                        }
                    } else {
                        want_fire = false;
                    }
                }
                if (plan_hits[0] <= 4 && me.weapon != "laser" && me.weapon != "bullet") {
                    want_fire = false;
                }
            } else {
                move_key = desired_move;
            }

            // Final exact simulator fire safety probe
            if (want_fire && (me.weapon == "bullet" || me.weapon == "laser" || me.weapon == "frag" || me.weapon == "homing")) {
                auto elapsed_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                    std::chrono::steady_clock::now() - t_start).count();
                if (elapsed_ms < 15) {
                    int h_fire = (me.weapon == "laser") ? 10 : 14;
                    if (!is_fire_safe_probe(sim, stride, my_idx, my_id, move_key, h_fire)) {
                        want_fire = false;
                    }
                }
            }

            // Team chat coordination
            if (my_team >= 0 && tick - st.last_say_tick >= 15) {
                if (!desired_say.empty()) {
                    // keep prepared message
                } else if (want_fire && (me.weapon == "laser" || me.weapon == "death_ray" || me.weapon == "frag")) {
                    desired_say = "W " + me.weapon + " 开火别挡线";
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
