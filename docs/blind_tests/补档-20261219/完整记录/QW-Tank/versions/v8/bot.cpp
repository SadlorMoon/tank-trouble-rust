// Tank Trouble Pure-4399 bot. C++17 + native zero-cheat simulator.
// Strategy: BFS maze navigation, full-circle bounce-shot sweep, probe-based
// survival planning, per-weapon special logic, team coordination via say.
#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>
#include <array>
#include <algorithm>
#include <chrono>

#include "json.hpp"
#include "tank_sim.h"

using json = nlohmann::json;
using Clock = std::chrono::steady_clock;

static constexpr double PI = 3.14159265358979323846;
static inline double rad(double d) { return d * PI / 180.0; }
static inline double deg(double r) { return r * 180.0 / PI; }
static inline double angDiff(double a, double b) { return std::fmod(a - b + 540.0, 360.0) - 180.0; }
static inline double bearing(double dx, double dy) { return std::fmod(deg(std::atan2(dx, -dy)) + 360.0, 360.0); }
static inline double hypot2(double x, double y) { return std::hypot(x, y); }

// key bits
enum { KF = 1, KB = 2, KL = 4, KR = 8, KS = 16 };

struct Tank {
    int id = -1;
    int team = -1;
    bool alive = false;
    double x = 0, y = 0, ang = 0;
    double vx = 0, vy = 0;
    std::string weapon = "bullet";
    json equip;
    int live_bullets = 0;
};

struct Wall { double x1, y1, x2, y2; };

struct Bot {
    tank_sim::SimClient sim;
    double S = 64, halfW = 4;
    int W = 0, H = 0;
    std::vector<Wall> walls;
    // grid adjacency: blocked edge between cells
    std::vector<std::array<bool, 4>> blocked; // dirs: 0=N,1=E,2=S,3=W
    bool maze_ready = false;
    int last_round = -1;
    // memory
    std::vector<std::pair<double, double>> my_mines;
    std::vector<std::pair<double, double>> prev_pos; // per tank id prev pos
    std::vector<std::pair<double, double>> vel;
    int prev_fire_key = 0;
    int last_fire_tick = -100;
    int last_mine_tick = -100;
    int last_say_tick = -100;
    int gat_hold_since = -1;
    double last_goal_x = 0, last_goal_y = 0;
    int stuck_ticks = 0;
    uint8_t prev_chosen = 0;
    double last_x = 0, last_y = 0;
    double anchor_x = 0, anchor_y = 0; int anchor_tick = 0;

    void build_maze(const json& maze);
    bool seg_blocked(double x1, double y1, double x2, double y2, double pad) const;
    bool los(double x1, double y1, double x2, double y2, double pad) const;
    int cell_of(double x, double y) const;
    std::vector<int> bfs_path(int from, int to) const;
    void reset_round();
    json decide(const json& obs, const std::string& line);
};

// ---- maze / geometry ----
void Bot::reset_round() {
    my_mines.clear();
    prev_pos.assign(16, {0, 0});
    vel.assign(16, {0, 0});
    prev_fire_key = 0;
    last_fire_tick = -100;
    last_mine_tick = -100;
    gat_hold_since = -1;
    stuck_ticks = 0;
    anchor_tick = 0; anchor_x = 0; anchor_y = 0;
    maze_ready = false;
}

void Bot::build_maze(const json& maze) {
    W = maze.value("width", 0);
    H = maze.value("height", 0);
    S = maze.value("scale", 64.0);
    halfW = std::floor(S / 16.0);
    walls.clear();
    for (const auto& w : maze.value("walls", json::array())) {
        if (w.size() >= 4) walls.push_back({w[0].get<double>(), w[1].get<double>(), w[2].get<double>(), w[3].get<double>()});
    }
    blocked.assign(W * H, {false, false, false, false});
    auto markV = [&](int gx, int y0, int y1) {
        for (int cy = y0; cy < y1; cy++) {
            if (cy < 0 || cy >= H) continue;
            if (gx > 0 && gx <= W - 1) { blocked[(cy * W + gx - 1)][1] = true; blocked[(cy * W + gx)][3] = true; }
        }
    };
    auto markH = [&](int gy, int x0, int x1) {
        for (int cx = x0; cx < x1; cx++) {
            if (cx < 0 || cx >= W) continue;
            if (gy > 0 && gy <= H - 1) { blocked[((gy - 1) * W + cx)][2] = true; blocked[(gy * W + cx)][0] = true; }
        }
    };
    for (const auto& w : walls) {
        if (std::fabs(w.x1 - w.x2) < 1e-6) {
            int gx = (int)std::lround(w.x1 / S);
            int y0 = (int)std::lround(std::min(w.y1, w.y2) / S), y1 = (int)std::lround(std::max(w.y1, w.y2) / S);
            markV(gx, y0, y1);
        } else if (std::fabs(w.y1 - w.y2) < 1e-6) {
            int gy = (int)std::lround(w.y1 / S);
            int x0 = (int)std::lround(std::min(w.x1, w.x2) / S), x1 = (int)std::lround(std::max(w.x1, w.x2) / S);
            markH(gy, x0, x1);
        }
    }
    maze_ready = true;
}

// segment vs wall (expanded by pad) intersection
bool Bot::seg_blocked(double x1, double y1, double x2, double y2, double pad) const {
    for (const auto& w : walls) {
        double wx1 = std::min(w.x1, w.x2) - pad, wx2 = std::max(w.x1, w.x2) + pad;
        double wy1 = std::min(w.y1, w.y2) - pad, wy2 = std::max(w.y1, w.y2) + pad;
        // Liang-Barsky
        double dx = x2 - x1, dy = y2 - y1;
        double t0 = 0, t1 = 1;
        double p[4] = {-dx, dx, -dy, dy};
        double q[4] = {x1 - wx1, wx2 - x1, y1 - wy1, wy2 - y1};
        bool ok = true;
        for (int i = 0; i < 4; i++) {
            if (std::fabs(p[i]) < 1e-12) { if (q[i] < 0) { ok = false; break; } }
            else {
                double r = q[i] / p[i];
                if (p[i] < 0) { if (r > t1) { ok = false; break; } if (r > t0) t0 = r; }
                else { if (r < t0) { ok = false; break; } if (r < t1) t1 = r; }
            }
        }
        if (ok) return true;
    }
    return false;
}
bool Bot::los(double x1, double y1, double x2, double y2, double pad) const { return !seg_blocked(x1, y1, x2, y2, pad); }

int Bot::cell_of(double x, double y) const {
    int cx = std::max(0, std::min(W - 1, (int)(x / S)));
    int cy = std::max(0, std::min(H - 1, (int)(y / S)));
    return cy * W + cx;
}

std::vector<int> Bot::bfs_path(int from, int to) const {
    if (from == to) return {from};
    std::vector<int> prev(W * H, -1);
    std::vector<int> q; q.reserve(W * H);
    q.push_back(from); prev[from] = from;
    const int dx[4] = {0, 1, 0, -1}, dy[4] = {-1, 0, 1, 0};
    for (size_t qi = 0; qi < q.size(); qi++) {
        int c = q[qi];
        if (c == to) break;
        int cx = c % W, cy = c / W;
        for (int d = 0; d < 4; d++) {
            if (blocked[c][d]) continue;
            int nx = cx + dx[d], ny = cy + dy[d];
            if (nx < 0 || ny < 0 || nx >= W || ny >= H) continue;
            int nc = ny * W + nx;
            if (prev[nc] != -1) continue;
            prev[nc] = c; q.push_back(nc);
        }
    }
    if (prev[to] == -1) return {};
    std::vector<int> path;
    for (int c = to; c != from; c = prev[c]) path.push_back(c);
    path.push_back(from);
    std::reverse(path.begin(), path.end());
    return path;
}

// ---- decision ----
struct Cand { uint8_t mask; double score; int hit_tick; bool kills; };

json Bot::decide(const json& obs, const std::string& line) {
    auto t_start = Clock::now();
    int round = obs.value("round", 0);
    int tick = obs.value("tick", 0);
    if (round != last_round) { reset_round(); last_round = round; }
    json out = {{"round", round}, {"tick", tick},
                {"forward", false}, {"backward", false}, {"left", false},
                {"right", false}, {"fire", false}, {"thought", ""}};

    int my_id = obs.value("my_id", 0);
    const json& tanks = obs["tanks"];
    int n = (int)tanks.size();
    int my_idx = -1;
    json me = json::object();
    for (int i = 0; i < n; i++) if (tanks[i].value("id", -1) == my_id) { my_idx = i; me = tanks[i]; }
    if (obs.contains("me") && obs["me"].is_object()) me.update(obs["me"]);
    if (!me.value("alive", false)) { prev_fire_key = 0; return out; }
    if (!maze_ready) build_maze(obs["maze"]);

    double mx = me.value("x", 0.0), my = me.value("y", 0.0);
    double ang = me.value("angle", 0.0);
    int my_team = me.contains("team") && !me["team"].is_null() ? me["team"].get<int>() : -1;
    std::string weapon = me.value("weapon", "bullet");
    json equip = me.value("equipment", json());
    bool has_shield = equip.is_object() && equip.value("kind", "") == "shield";
    bool has_toro = equip.is_object() && equip.value("kind", "") == "el_toro";

    // velocity estimate
    if (tick > 0) { vel[my_id] = {mx - prev_pos[my_id].first, my - prev_pos[my_id].second}; }
    prev_pos[my_id] = {mx, my};

    sim.load_obs(line);

    // gather enemies / teammates
    std::vector<int> enemies, mates;
    for (int i = 0; i < n; i++) {
        const json& t = tanks[i];
        if (!t.value("alive", false) || t.value("id", -1) == my_id) continue;
        int tt = t.contains("team") && !t["team"].is_null() ? t["team"].get<int>() : -1;
        if (my_team >= 0 && tt == my_team) mates.push_back(i); else enemies.push_back(i);
    }
    auto is_enemy_id = [&](int id) {
        for (int i : enemies) if (tanks[i].value("id", -1) == id) return true;
        return false;
    };
    auto is_mate_id = [&](int id) {
        for (int i : mates) if (tanks[i].value("id", -1) == id) return true;
        return false;
    };

    // target: nearest enemy; in team mode bias toward enemy nearest team centroid (focus fire)
    double cx0 = mx, cy0 = my;
    if (my_team >= 0 && !mates.empty()) {
        double sx = mx, sy = my; int cnt = 1;
        for (int i : mates) { sx += tanks[i].value("x", 0.0); sy += tanks[i].value("y", 0.0); cnt++; }
        cx0 = sx / cnt; cy0 = sy / cnt;
    }
    int tgt = -1; double best_d = 1e18;
    for (int i : enemies) {
        double ex = tanks[i].value("x", 0.0), ey = tanks[i].value("y", 0.0);
        double d = hypot2(ex - mx, ey - my);
        if (my_team >= 0) d = 0.5 * d + 0.5 * hypot2(ex - cx0, ey - cy0);
        if (d < best_d) { best_d = d; tgt = i; }
    }
    if (tgt >= 0) best_d = hypot2(tanks[tgt].value("x", 0.0) - mx, tanks[tgt].value("y", 0.0) - my);

    // ---- goal selection ----
    double gx = mx, gy = my; bool have_goal = false;
    // crates: go pick up if we have bullet weapon
    const json& crates = obs.value("crates", json::array());
    if (weapon == "bullet" && !crates.empty()) {
        double bc = 1e18;
        for (const auto& c : crates) {
            double cx = c.value("x", 0.0), cy = c.value("y", 0.0);
            double d = hypot2(cx - mx, cy - my);
            if (d < bc) { bc = d; gx = cx; gy = cy; have_goal = true; }
        }
        if (have_goal && bc > 6.0 * S) have_goal = false; // too far, ignore
    }
    if (!have_goal && tgt >= 0) {
        // engage: move toward enemy but keep some distance
        gx = tanks[tgt].value("x", 0.0); gy = tanks[tgt].value("y", 0.0); have_goal = true;
    }

    // BFS waypoint
    double wx = gx, wy = gy;
    if (have_goal && maze_ready) {
        int fc = cell_of(mx, my), tc = cell_of(gx, gy);
        auto path = bfs_path(fc, tc);
        if (path.size() >= 2) {
            int nc = path[1];
            wx = (nc % W + 0.5) * S; wy = (nc / W + 0.5) * S;
        } else if (!path.empty()) { wx = gx; wy = gy; }
    }
    double goal_ang = bearing(wx - mx, wy - my);

    // ---- aiming sweep (bullet / frag / homing / remote / laser) ----
    double aim_ang = ang; bool have_shot = false; double best_shot_score = -1e18; int best_shot_bounces = 99;
    int live_bullets = me.value("live_bullets", 0);
    int max_bullets = me.value("max_bullets", 5);
    bool can_fire_bullet = (weapon == "bullet") && (live_bullets < (my_team >= 0 ? 3 : max_bullets));
    double muzzle = 0.28125 * S, bspeed = 0.09 * S;
    auto trace_at = [&](double a, int maxt) {
        double r = rad(a);
        return json::parse(sim.trace_bullet_hit(mx + std::sin(r) * muzzle, my - std::cos(r) * muzzle,
            std::sin(r) * bspeed, -std::cos(r) * bspeed, my_id, maxt, 250));
    };
    if (weapon == "bullet" || weapon == "frag" || weapon == "homing") {
        // sweep full circle 10-degree steps
        int steps = (n <= 2) ? 36 : (n <= 4 ? 30 : (n <= 6 ? 18 : 12));
        double step_deg = 360.0 / steps;
        for (int k = 0; k < steps; k++) {
            if (k % 6 == 0 && std::chrono::duration<double, std::milli>(Clock::now() - t_start).count() > 12.0) break;
            double a = k * step_deg;
            auto tr = trace_at(a, 70);
            int ht = tr.contains("hit_tank") && !tr["hit_tank"].is_null() ? tr["hit_tank"].get<int>() : -1;
            if (ht < 0 || ht == my_id || is_mate_id(ht)) continue;
            if (!is_enemy_id(ht)) continue;
            if (tr.value("hit_shield", false)) continue;
            int bounces = tr.value("bounces", 0);
            int ticks = tr.value("ticks", 90);
            double align = std::fabs(angDiff(a, ang));
            double sc = 200.0 - ticks * 1.0 - bounces * 18.0 - align * 0.6;
            if (sc > best_shot_score) { best_shot_score = sc; aim_ang = a; have_shot = true; best_shot_bounces = bounces; }
        }
    }

    // ---- movement candidate search via lightweight probe ----
    int horizon = (n <= 2) ? 18 : (n <= 4 ? 13 : (n <= 6 ? 11 : 8));
    std::vector<uint8_t> cand_masks = {KF, KL, KR, KF | KL, KF | KR, 0, KB, KB | KL, KB | KR};
    int P = (n <= 4) ? 9 : (n <= 6 ? 6 : 5);
    double goal_dist_now = hypot2(gx - mx, gy - my);
    double align_w = have_shot ? 0.20 : 0.12;
    int best_p = 0; double best_sc = -1e18;
    double align_target = have_shot ? aim_ang : goal_ang;
    auto align_score = [&](uint8_t m) {
        double diff = angDiff(align_target, ang);
        double turn = ((m & KR) ? 10.0 : 0.0) - ((m & KL) ? 10.0 : 0.0);
        double closest;
        if (turn == 0) closest = std::fabs(diff);
        else if (turn > 0) closest = (diff > 0) ? std::max(0.0, diff - 10.0 * horizon) : std::fabs(diff);
        else closest = (diff < 0) ? std::max(0.0, -diff - 10.0 * horizon) : std::fabs(diff);
        return -closest;
    };
    bool use_step = true;
    if (n > 4) { P = std::min(P, 5); horizon = std::min(horizon, 8); }
    if (use_step) {
        // real wall-aware rollouts
        sim.save_slot(0);
        std::vector<uint8_t> keys(n, 0);
        for (int p = 0; p < P; p++) {
            if (p >= 2 && std::chrono::duration<double, std::milli>(Clock::now() - t_start).count() > 16.0) break;
            sim.restore_slot(0);
            uint8_t m = cand_masks[p];
            keys[my_idx] = m;
            json st = json::parse(sim.step_n(keys, horizon));
            const json& mt = st["tanks"][my_idx];
            bool alive = mt.value("alive", false);
            double ex = mt.value("x", mx), ey = mt.value("y", my), ea = mt.value("angle", ang);
            bool kills_enemy = false, kills_mate = false;
            for (const auto& h : st.value("hits", json::array())) {
                int ow = h.value("owner", -1), vi = h.value("victim", -1);
                if (ow == my_id && is_enemy_id(vi)) kills_enemy = true;
                if (ow == my_id && is_mate_id(vi)) kills_mate = true;
            }
            double prog = goal_dist_now - hypot2(gx - ex, gy - ey);
            double align = align_score(m);
            double sc = prog * 1.0 + align * align_w;
            if (!alive) sc -= 2000.0;
            if (kills_enemy) sc += 400.0;
            if (kills_mate) sc -= 600.0;
            if (m == 0) sc -= 3.0;
            double disp = hypot2(ex - mx, ey - my);
            if ((m & (KF | KB)) && disp < 0.15 * S) sc -= 25.0;
            if (my_team >= 0 && !mates.empty()) {
                double nd = 1e18;
                for (int i : mates) nd = std::min(nd, hypot2(tanks[i].value("x", 0.0) - ex, tanks[i].value("y", 0.0) - ey));
                if (nd < 3.0 * S) sc += 12.0; else sc -= 8.0;
            }
            if (sc > best_sc) { best_sc = sc; best_p = p; }
        }
        sim.restore_slot(0);
    } else {
        std::vector<uint8_t> packed((size_t)P * horizon * n, 0);
        for (int p = 0; p < P; p++)
            for (int t = 0; t < horizon; t++)
                packed[((size_t)p * horizon + t) * n + my_idx] = cand_masks[p];
        json pr = json::parse(sim.probe_raw(packed, n, horizon, my_id));
        const json& results = pr["results"];
        for (int p = 0; p < P; p++) {
            const json& r = results[p];
            int hit_tick = r.contains("hit_tick") && !r["hit_tick"].is_null() ? r["hit_tick"].get<int>() : 9999;
            bool kills_enemy = false, kills_mate = false;
            if (r.contains("hits")) for (const auto& h : r["hits"]) {
                int ow = h.value("owner", -1), vi = h.value("victim", -1);
                if (ow == my_id && is_enemy_id(vi)) kills_enemy = true;
                if (ow == my_id && is_mate_id(vi)) kills_mate = true;
            }
            uint8_t m = cand_masks[p];
            double turn = ((m & KR) ? 10.0 : 0.0) - ((m & KL) ? 10.0 : 0.0);
            double end_ang = ang + turn * horizon;
            double avg_ang = ang + turn * horizon * 0.5;
            double spd = ((m & KF) ? 4.0 : 0.0) - ((m & KB) ? 2.5 : 0.0);
            double ar = rad(avg_ang);
            double ex = mx + std::sin(ar) * spd * horizon * (S / 50.0);
            double ey = my - std::cos(ar) * spd * horizon * (S / 50.0);
            double prog = goal_dist_now - hypot2(gx - ex, gy - ey);
            double align = align_score(m);
            double sc = prog * (have_shot ? 0.3 : 1.0) + align * (have_shot ? 0.5 : align_w);
            if (hit_tick < 9999) sc -= 2000.0 + (horizon - hit_tick) * 3.0;
            if (kills_enemy) sc += 400.0;
            if (kills_mate) sc -= 600.0;
            if (m == 0) sc -= 3.0;
            if (m & KF) {
                double fr = rad(ang);
                if (seg_blocked(mx, my, mx + std::sin(fr) * 0.6 * S, my - std::cos(fr) * 0.6 * S, halfW + 0.18 * S)) sc -= 12.0;
            }
            // team cohesion: avoid being isolated
            if (my_team >= 0 && !mates.empty()) {
                double nd = 1e18;
                for (int i : mates) nd = std::min(nd, hypot2(tanks[i].value("x", 0.0) - ex, tanks[i].value("y", 0.0) - ey));
                if (nd < 3.0 * S) sc += 12.0; else sc -= 8.0;
            }
            if (sc > best_sc) { best_sc = sc; best_p = p; }
        }
    }
    uint8_t chosen = cand_masks[best_p];
    if (getenv("TANK_DEBUG")) fprintf(stderr, "t%d idx%d best_p%d sc%.1f shot%d aim%.0f ang%.0f goal%.0f,%0.f\n", tick, my_idx, best_p, best_sc, have_shot, aim_ang, ang, gx, gy);
    // stuck escape: if barely moving for several ticks, force reverse+turn
    // anchor-based stuck detection: catches turning-in-place and idling against walls
    if (hypot2(mx - anchor_x, my - anchor_y) > 1.2 * S) { anchor_x = mx; anchor_y = my; anchor_tick = tick; }
    int stuck_for = tick - anchor_tick;
    if (stuck_for > 14) {
        chosen = ((stuck_for / 8) % 2 == 0) ? (KB | KL) : (KB | KR);
    }
    prev_chosen = chosen;

    // ---- fire decision ----
    bool fire = false;
    if (weapon == "bullet") {
        // fire if current heading hits enemy safely
        auto tr = trace_at(ang, 90);
        int ht = tr.contains("hit_tank") && !tr["hit_tank"].is_null() ? tr["hit_tank"].get<int>() : -1;
        int cb = tr.value("bounces", 0);
        bool safe = (ht >= 0 && ht != my_id && is_enemy_id(ht) && !tr.value("hit_shield", false) && cb <= 2);
        if (safe && can_fire_bullet) fire = true;
        // avoid forward-after-fire self kill
        if (fire) { chosen &= ~KF; last_fire_tick = tick; }
        if (tick - last_fire_tick <= 2) chosen &= ~KF;
        // keep moving after firing so returning bounce shots miss us
        if (tick - last_fire_tick <= 30 && (chosen & (KF | KB)) == 0 && !have_shot) chosen |= KF;
    } else if (weapon == "laser") {
        // fire when aimer hits enemy: use my_aimer proximity to enemy
        const json& aim = me.value("my_aimer", json());
        if (aim.is_array() && aim.size() >= 2) {
            for (int i : enemies) {
                double ex = tanks[i].value("x", 0.0), ey = tanks[i].value("y", 0.0);
                for (size_t s = 0; s + 1 < aim.size(); s++) {
                    double ax = aim[s][0].get<double>(), ay = aim[s][1].get<double>();
                    double bx = aim[s + 1][0].get<double>(), by = aim[s + 1][1].get<double>();
                    // point-seg dist
                    double dx = bx - ax, dy = by - ay; double L2 = dx * dx + dy * dy;
                    double t = L2 > 0 ? std::max(0.0, std::min(1.0, ((ex - ax) * dx + (ey - ay) * dy) / L2)) : 0;
                    double px = ax + t * dx, py = ay + t * dy;
                    if (hypot2(ex - px, ey - py) < 0.35 * S) { fire = true; break; }
                }
                if (fire) break;
            }
        }
        if (fire) chosen &= ~KF;
    } else if (weapon == "frag") {
        // fire frag toward enemy, then detonate when near
        const json& mf = me.value("my_frag", json());
        if (mf.is_object()) {
            double fx = mf.value("x", 0.0), fy = mf.value("y", 0.0);
            bool near_enemy = false;
            for (int i : enemies) if (hypot2(tanks[i].value("x", 0.0) - fx, tanks[i].value("y", 0.0) - fy) < 1.2 * S) near_enemy = true;
            bool far_self = hypot2(mx - fx, my - fy) > 1.5 * S;
            if (mf.value("can_detonate", false) && near_enemy && far_self) fire = true;
        } else if (have_shot) {
            double d = angDiff(aim_ang, ang);
            if (std::fabs(d) < 8) fire = true;
            else if (d < 0) { chosen |= KL; chosen &= ~KR; } else { chosen |= KR; chosen &= ~KL; }
        }
    } else if (weapon == "gatling") {
        // hold fire to warm up & spray when roughly facing enemy
        if (tgt >= 0) {
            double d = std::fabs(angDiff(bearing(tanks[tgt].value("x", 0.0) - mx, tanks[tgt].value("y", 0.0) - my), ang));
            if (d < 25) fire = true;
        }
    } else if (weapon == "homing") {
        if (have_shot) { double d = angDiff(aim_ang, ang); if (std::fabs(d) < 10) fire = true; }
        else if (tgt >= 0) fire = true; // homing tracks; just launch
    } else if (weapon == "remote") {
        const json& rc = me.value("my_rc_missile", json());
        if (rc.is_object()) {
            // steer missile toward nearest enemy
            double rx = rc.value("x", 0.0), ry = rc.value("y", 0.0);
            double ra = rc.value("angle", 0.0);
            int bt = -1; double bd = 1e18;
            for (int i : enemies) { double d = hypot2(tanks[i].value("x", 0.0) - rx, tanks[i].value("y", 0.0) - ry); if (d < bd) { bd = d; bt = i; } }
            if (bt >= 0) {
                double want = bearing(tanks[bt].value("x", 0.0) - rx, tanks[bt].value("y", 0.0) - ry);
                double d = angDiff(want, ra);
                if (d < -7) { chosen |= KL; chosen &= ~KR; } else if (d > 7) { chosen |= KR; chosen &= ~KL; }
            }
            chosen &= ~(KF | KB);
        } else if (tgt >= 0) {
            double d = std::fabs(angDiff(bearing(tanks[tgt].value("x", 0.0) - mx, tanks[tgt].value("y", 0.0) - my), ang));
            if (d < 12) fire = true;
        }
    } else if (weapon == "death_ray") {
        // charge when enemy roughly ahead within range; locks movement
        if (tgt >= 0) {
            double d = std::fabs(angDiff(bearing(tanks[tgt].value("x", 0.0) - mx, tanks[tgt].value("y", 0.0) - my), ang));
            if (d < 20 && best_d < 9 * S) fire = true;
        }
        if (fire) chosen &= ~(KF | KB);
    } else if (weapon == "mine") {
        int mines_left = me.value("mines_left", 0);
        // drop mines near enemy path / when enemy close behind
        if (mines_left > 0 && tick - last_mine_tick > 25) {
            bool enemy_near = false;
            for (int i : enemies) if (hypot2(tanks[i].value("x", 0.0) - mx, tanks[i].value("y", 0.0) - my) < 3.5 * S) enemy_near = true;
            if (enemy_near || tick % 60 == 0) { fire = true; last_mine_tick = tick; my_mines.push_back({mx, my}); }
        }
    }

    // el_toro: charge when enemy ahead close
    if (has_toro && weapon == "bullet" && tgt >= 0) {
        double d = std::fabs(angDiff(bearing(tanks[tgt].value("x", 0.0) - mx, tanks[tgt].value("y", 0.0) - my), ang));
        std::string ph = equip.value("phase", "ready");
        if (ph == "ready" && d < 15 && best_d < 4 * S && best_d > 0.8 * S) { fire = true; chosen |= KF; }
    }

    // ---- team chat ----
    if (my_team >= 0 && tick - last_say_tick >= 6) {
        if (tick == 0) { out["say"] = "go"; last_say_tick = tick; }
        else if (tgt >= 0 && tick % 40 == 0) {
            out["say"] = "focus " + std::to_string(tanks[tgt].value("id", -1));
            last_say_tick = tick;
        }
    }

    // thought
    const char* th = "机动";
    if (fire) th = "开火";
    else if (have_shot) th = "瞄准";
    else if (have_goal && weapon == "bullet" && !crates.empty()) th = "抢箱";
    out["thought"] = th;

    out["forward"] = (chosen & KF) != 0;
    out["backward"] = (chosen & KB) != 0;
    out["left"] = (chosen & KL) != 0;
    out["right"] = (chosen & KR) != 0;
    out["fire"] = fire;
    prev_fire_key = fire ? 1 : 0;
    return out;
}

// ---- main ----
int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    Bot bot;
    bot.sim.rules();
    std::string line;
    while (std::getline(std::cin, line)) {
        if (line.empty()) continue;
        json obs = json::parse(line, nullptr, false);
        if (obs.is_discarded()) continue;
        std::string type = obs.value("type", "");
        if (type == "end") break;
        if (type != "tick") continue;
        json out = bot.decide(obs, line);
        std::cout << out.dump() << '\n' << std::flush;
    }
    return 0;
}
