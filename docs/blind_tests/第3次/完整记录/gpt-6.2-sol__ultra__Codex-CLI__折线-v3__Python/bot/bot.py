"""Zhexian, a local JSON-Lines bot for the Pure 4399 SDK."""

import json
import math
import sys

from maze import Maze, angle_error, bearing, direction, squared


FORECAST = 9
STEERING = (-10, 0, 10)
DRIVE_SPEEDS = (0.0, 0.08, -0.05)
MUZZLE = 0.28125


def name_of(value):
    if isinstance(value, dict):
        return value.get("kind") or value.get("type") or next(iter(value), None)
    return value


def lane_distance(origin, heading, target):
    dx, dy = target[0] - origin[0], target[1] - origin[1]
    fx, fy = heading
    return dx * fx + dy * fy, abs(dx * fy - dy * fx)


def beam_segments(points, scale):
    for (x, y), (nx, ny) in zip(points, points[1:]):
        dx, dy = (nx - x) / scale, (ny - y) / scale
        width = math.hypot(dx, dy)
        if width > 0.001:
            yield (x / scale, y / scale), (dx / width, dy / width), width


class Bot:
    def __init__(self):
        self.round = None

    def start_round(self, obs):
        self.round = obs["round"]
        self.maze = Maze(obs["maze"])
        self.last_pos = {}
        self.last_mine_tick = -100
        self.last_drive = 0
        self.last_say = -100
        self.last_text = ""
        self.ally_intents = {}
        self.ally_lanes = {}
        self.last_warning = -100
        self.stuck = 0

    def read_team(self, obs, allies):
        ally_ids = {tank["id"] for tank, _ in allies}
        tick = obs["tick"]
        for message in obs.get("team_msgs", []):
            sender = message["from"]
            text = message["text"]
            if sender not in ally_ids:
                continue
            if text == "hold" or text.startswith(("box ", "mark ")):
                self.ally_intents[sender] = (message["tick"], text)
            elif text.startswith("lane "):
                fields = text.split()
                if len(fields) == 4 and all(field.isdecimal() and len(field) <= 4 for field in fields[1:]):
                    x, y, angle = map(int, fields[1:])
                    self.ally_lanes[sender] = (message["tick"], (x / 20, y / 20), direction(angle))
        return {sender: text for sender, (sent, text) in self.ally_intents.items()
                if sender in ally_ids and tick - sent < 26}

    def immediate_lanes(self, obs, allies):
        maze = self.maze
        my_id, tick = obs["my_id"], obs["tick"]
        ally_ids = {tank["id"] for tank, _ in allies}
        for key, weight, last in (("aimers", 0.95, 3), ("lasers", 2.9, 4)):
            for path in obs.get(key, []):
                if key == "aimers" and path["owner"] == my_id:
                    continue
                for start, heading, length in beam_segments(path["points"], maze.scale):
                    yield start, heading, length, weight, 1, last
        for ray in obs.get("death_rays", []):
            charging = ray["phase"] in ("warmup", "charging", "charge")
            starts = max(1, 15 - ray["tick"]) if charging else 1
            if starts <= FORECAST:
                for start, heading, length in beam_segments([ray["origin"], ray["end"]], maze.scale):
                    yield start, heading, length, 2.3, starts, min(FORECAST, starts + 4)
        for sender, (sent, origin, heading) in self.ally_lanes.items():
            if sender not in ally_ids or tick - sent > 7:
                continue
            # Clip a friendly fire warning to the visible corridor.
            limit = 0.3
            while limit < 2.4 and not maze.blocked(origin[0] + heading[0] * limit, origin[1] + heading[1] * limit):
                limit += 0.13
            yield origin, heading, limit, 0.45, 2, 5

    def target_and_route(self, obs, pos, enemies, allies, intents):
        maze = self.maze
        x, y = pos
        cell = maze.cell(pos)
        paths = maze.paths(cell)

        def route_distance(point):
            path, _ = paths.get(maze.cell(point), (100, cell))
            return path + 0.33 * math.hypot(point[0] - x, point[1] - y)

        target = None
        visible = False
        best = math.inf
        for tank, point in enemies:
            dx, dy = point[0] - x, point[1] - y
            distance = max(0.001, math.hypot(dx, dy))
            clear = maze.line_clear(x, y, dx / distance, dy / distance, distance, 0.025)
            weight = distance * 0.65 if clear else route_distance(point) + 0.9
            marked = any(sender < obs["my_id"] and text == f"mark {tank['id']}"
                         for sender, text in intents.items())
            if marked and not (clear and distance < 1.35):
                weight += 0.65
            if weight < best:
                best, target, visible = weight, (tank, point), clear

        command = "hold"
        goal = target[1] if target else pos
        item_goal = False
        if target:
            command = f"mark {target[0]['id']}"
        hold_for_combat = visible and target and squared(goal[0] - x, goal[1] - y) < 1.45 ** 2
        if obs["me"]["weapon"] == "bullet" and not name_of(obs["me"].get("equipment")) and not hold_for_combat:
            crate_cost = 3.5 if obs.get("mode") == "brawl" else 2.9
            for box in obs.get("crates", []):
                point = maze.point(box)
                column, row = (round(v * 10) for v in point)
                claim = f"box {column} {row}"
                distance = route_distance(point)
                if distance >= crate_cost:
                    continue
                if any(intents.get(tank["id"]) == claim and
                       (squared(ally[0] - point[0], ally[1] - point[1]), tank["id"]) <=
                       (squared(x - point[0], y - point[1]) + 0.4, obs["my_id"])
                       for tank, ally in allies):
                    continue
                goal, crate_cost, command, item_goal = point, distance, claim, True

        target_cell = maze.cell(goal)
        _, next_cell = paths.get(target_cell, (0, cell))
        way_x, way_y = goal
        if next_cell != cell:
            dx, dy = goal[0] - x, goal[1] - y
            length = math.hypot(dx, dy)
            if not (visible and not item_goal) and (length < 0.001 or
                    not maze.line_clear(x, y, dx / length, dy / length, length, 0.18)):
                way_x, way_y = next_cell[0] + 0.5, next_cell[1] + 0.5
        if self.stuck >= 9 and next_cell != cell:
            way_x, way_y = next_cell[0] + 0.5, next_cell[1] + 0.5
        return target, visible, (way_x, way_y), item_goal, command

    def bullet_forecast(self, obs, pos):
        maze = self.maze
        x, y = pos
        close = []
        for entity in (*obs.get("bullets", []), *obs.get("projectiles", [])):
            if "vx" not in entity or "vy" not in entity:
                continue
            bx, by = maze.point(entity)
            vx, vy = entity["vx"] / maze.scale, entity["vy"] / maze.scale
            reach = 0.66 + (abs(vx) + abs(vy) + 0.08) * FORECAST
            distance = squared(x - bx, y - by)
            if distance < reach * reach:
                lifetime = entity.get("ticks_left")
                substeps = 5 if entity.get("kind") in ("homing", "remote") else 7
                close.append((distance, bx, by, vx, vy, FORECAST if lifetime is None else lifetime, substeps))
        close.sort()
        forecast = [[] for _ in range(FORECAST + 1)]
        for _, bx, by, vx, vy, lifetime, substeps in close[:24]:
            for tick in range(1, 1 + min(FORECAST, lifetime)):
                bx, by, vx, vy = maze.projectile_step(bx, by, vx, vy, substeps)
                forecast[tick].append((bx, by))
        return forecast

    def move_options(self, obs, pos, waypoint, target, visible, item_goal, allies):
        maze, me = self.maze, obs["me"]
        x, y = pos
        heading = me["angle"]
        wx, wy = waypoint
        goal_distance = math.hypot(wx - x, wy - y)
        wanted = heading if goal_distance < 0.015 else bearing(wx - x, wy - y)
        forecast = self.bullet_forecast(obs, pos)
        lanes = []
        for lane in self.immediate_lanes(obs, allies):
            start, vector, length, *_ = lane
            along, side = lane_distance(start, vector, pos)
            if -0.92 < along < length + 0.92 and side < 0.98:
                lanes.append(lane)
        danger = any(forecast) or bool(lanes)
        preferred_gap = 0.72
        weapon = me["weapon"]
        equipment = name_of(me.get("equipment"))
        if weapon in ("laser", "gatling", "death_ray"):
            preferred_gap = 0.96
        if equipment == "el_toro" or weapon == "laser":
            preferred_gap = 1.18
        front = {"laser": 0.346, "remote": 0.374, "homing": 0.334,
                 "gatling": 0.320, "frag": 0.303, "death_ray": 0.277}.get(weapon, 0.244)
        fighting = visible and not item_goal and target is not None
        hazard_mines = [maze.point(mine) for mine in obs.get("mines", [])]
        enemies_muzzle = None
        if fighting:
            enemy, enemy_pos = target
            if squared(x - enemy_pos[0], y - enemy_pos[1]) < 2.1 ** 2:
                enemies_muzzle = enemy_pos, direction(enemy["angle"])

        best_score = -math.inf
        action = 0, 0.0, False
        for turn in STEERING:
            fx, fy = direction(heading + turn)
            mx, my = direction(heading + turn * 0.6)
            error = abs(angle_error(wanted, heading + turn))
            for speed in DRIVE_SPEEDS:
                px, py = x + speed * mx, y + speed * my
                allowed = maze.hull_clear(px, py, fx, fy, front)
                if speed and not allowed:
                    continue
                if not allowed:
                    px, py = x, y
                distance = math.hypot(wx - px, wy - py)
                if fighting:
                    advance = abs(goal_distance - preferred_gap) - abs(distance - preferred_gap)
                    score = 4.7 * advance - 0.011 * error
                else:
                    advance = goal_distance - distance
                    drive_error = (180 - error) if speed < 0 else error
                    score = 6.3 * advance - 0.007 * drive_error
                    if speed <= 0:
                        score -= 0.12
                if not allowed:
                    score -= 0.14
                if speed and speed * self.last_drive < 0:
                    score -= 0.07
                if self.stuck >= 7 and speed < 0:
                    score += 0.13

                if danger or enemies_muzzle or hazard_mines:
                    xx, yy, step = px, py, speed
                    risk = 0.0
                    for time in range(1, FORECAST + 1):
                        if time != 1 and step:
                            nx, ny = xx + fx * step, yy + fy * step
                            if maze.blocked(nx, ny, 0.15):
                                step = 0.0
                            else:
                                xx, yy = nx, ny
                        discount = 1.0 - 0.07 * (time - 1)
                        for bx, by in forecast[time]:
                            dx, dy = bx - xx, by - yy
                            ahead = fx * dx + fy * dy
                            side = abs(fx * dy - fy * dx)
                            front_extent = 0.30 if side < 0.09 else 0.231
                            hull_gap = max(0.0, ahead - front_extent, -ahead - 0.225, side - 0.18)
                            if hull_gap < 0.15:
                                risk += discount * (0.15 - hull_gap) * 12.6
                        for start, vector, length, weight, first, last in lanes:
                            if first <= time <= last:
                                along, side = lane_distance(start, vector, (xx, yy))
                                if -0.12 < along < length + 0.16 and side < 0.33:
                                    risk += discount * weight * (0.33 - side)
                        if time in (3, 6, 9):
                            if enemies_muzzle:
                                along, side = lane_distance(*enemies_muzzle, (xx, yy))
                                if MUZZLE < along < 2.1 and side < 0.29:
                                    risk += (0.29 - side) * 1.15
                            for bx, by in hazard_mines:
                                ds = squared(bx - xx, by - yy)
                                if ds < 0.49 ** 2:
                                    risk += 3.0 * (0.49 ** 2 - ds)
                    score -= risk
                fire = bool((allowed or not turn) and self.fire(obs, target, allies, ((px, py), (fx, fy)), speed))
                if fire:
                    score += {"laser": 1.12, "death_ray": 0.82, "gatling": 0.65,
                              "mine": 0.20}.get(weapon, 0.70 if equipment == "el_toro" else 0.50)
                if score > best_score:
                    best_score = score
                    action = turn, speed, fire
        return action, danger

    def steer_remote(self, me, enemies):
        missile = me["my_rc_missile"]
        if not enemies:
            return 0
        maze = self.maze
        x, y = maze.point(missile)
        choice = min(enemies, key=lambda entry: squared(entry[1][0] - x, entry[1][1] - y))
        goal = choice[1]
        cell = maze.cell((x, y))
        _, next_cell = maze.paths(cell).get(maze.cell(goal), (0, cell))
        dx, dy = goal[0] - x, goal[1] - y
        length = max(0.001, math.hypot(dx, dy))
        if next_cell != cell and not maze.line_clear(x, y, dx / length, dy / length, length):
            center = (next_cell[0] + 0.5, next_cell[1] + 0.5)
            dx, dy = center[0] - x, center[1] - y
        angle = missile.get("angle")
        if angle is None:
            angle = bearing(missile.get("vx", 0), missile.get("vy", -1))
        error = angle_error(bearing(dx, dy), angle)
        return -10 if error < -7 else 10 if error > 7 else 0

    def laser_shot(self, shot, target, allies, aimer):
        (px, py), (fx, fy) = shot
        muzzle_x, muzzle_y = px + fx * MUZZLE, py + fy * MUZZLE
        if squared(target[0] - px, target[1] - py) > 4.2 ** 2:
            return False
        rays = beam_segments(aimer, self.maze.scale) if aimer else self.maze.reflected_ray(muzzle_x, muzzle_y, fx, fy)
        hit = False
        for index, (start, heading, length) in enumerate(rays):
            along, side = lane_distance(start, heading, target)
            if -0.04 < along < length + 0.10 and side < 0.205:
                hit = True
            if index:
                along, side = lane_distance(start, heading, (px, py))
                if -0.08 < along < length + 0.12 and side < 0.27:
                    return False
            for _, point in allies:
                along, side = lane_distance(start, heading, point)
                if -0.08 < along < length + 0.12 and side < 0.34:
                    return False
        return hit

    def fire(self, obs, target, allies, shot, speed):
        if not target:
            return False
        me, maze = obs["me"], self.maze
        (px, py), (fx, fy) = shot
        enemy, point = target
        weapon, equipment = me["weapon"], name_of(me.get("equipment"))
        if me.get("trigger_latched") and weapon != "gatling":
            return False
        if weapon == "laser":
            aimer = me.get("my_aimer") if not speed and (fx, fy) == direction(me["angle"]) else None
            return self.laser_shot(shot, point, allies, aimer)
        frag = me.get("my_frag")
        if frag:
            if not frag.get("can_detonate", True):
                return False
            bx, by = maze.point(frag)
            close_enemy = squared(bx - point[0], by - point[1]) < 0.77 ** 2
            teammates_clear = all(squared(bx - x, by - y) > 1.26 ** 2 for _, (x, y) in allies)
            return close_enemy and teammates_clear and squared(bx - px, by - py) > 0.83 ** 2

        along, side = lane_distance((px, py), (fx, fy), point)
        estimate = point
        if enemy["id"] in self.last_pos and weapon in ("bullet", "frag", "gatling"):
            previous = self.last_pos[enemy["id"]]
            lead = min(4, max(0, (along - MUZZLE) / 0.15))
            estimate = (point[0] + (point[0] - previous[0]) * lead,
                        point[1] + (point[1] - previous[1]) * lead)
            if maze.blocked(*estimate, 0.12):
                estimate = point
        predicted_along, predicted_side = lane_distance((px, py), (fx, fy), estimate)
        allies_in_lane = any(0.03 < distance < max(1.28, along + 0.60) and offset < 0.37
                             for distance, offset in (lane_distance((px, py), (fx, fy), p) for _, p in allies))
        if allies_in_lane:
            return False

        if weapon == "mine":
            if obs["tick"] - self.last_mine_tick >= 25 and squared(px - point[0], py - point[1]) < 2.5 ** 2:
                if speed and maze.line_clear(px, py, fx, fy, 0.49) and not any(
                        squared(ax - px, ay - py) < 0.9 ** 2 for _, (ax, ay) in allies):
                    return True
            return False
        if weapon == "bullet" and me.get("live_bullets", 0) >= me.get("max_bullets", 5) and equipment != "el_toro":
            return False
        if along < 0.24:
            return False
        minimum = {"death_ray": 0.43, "remote": 0.70, "homing": 0.77,
                   "el_toro": 0.55, "gatling": 0.64}.get(equipment if equipment == "el_toro" else weapon, 0.49)
        if not maze.line_clear(px, py, fx, fy, minimum):
            return False
        spread = {"remote": 0.39, "frag": 0.38, "homing": 0.43,
                  "death_ray": 0.26, "gatling": 0.30}.get(weapon, 0.22)
        max_range = {"remote": 2.40, "death_ray": 3.2, "homing": 2.55,
                     "gatling": 3.1, "frag": 3.15}.get(weapon, 3.0)
        if equipment == "el_toro":
            spread, max_range = 0.34, 2.45
        if weapon == "gatling" and me.get("gatling", {}).get("active"):
            spread += 0.13
        return (predicted_along < max_range and (predicted_side <= spread or side < spread * 0.76)
                and maze.line_clear(px, py, fx, fy, max(minimum, min(along, predicted_along) - 0.16)))

    def act(self, obs):
        if self.round != obs["round"] or obs["tick"] == 0:
            self.start_round(obs)
        tick, me = obs["tick"], obs["me"]
        action = {"round": self.round, "tick": tick, "forward": False, "backward": False,
                  "left": False, "right": False, "fire": False}
        if not me["alive"] or obs.get("phase") in ("frozen", "reset", "end"):
            return action
        position = self.maze.point(me)
        my_id, team = obs["my_id"], me.get("team")
        enemies, allies, positions = [], [], {}
        for tank in obs["tanks"]:
            if not tank["alive"]:
                continue
            point = self.maze.point(tank)
            positions[tank["id"]] = point
            if tank["id"] != my_id:
                (allies if team is not None and tank.get("team") == team else enemies).append((tank, point))
        prior = self.last_pos.get(my_id)
        if prior and self.last_drive and squared(position[0] - prior[0], position[1] - prior[1]) < 0.02 ** 2:
            self.stuck += 1
        else:
            self.stuck = max(0, self.stuck - 2)

        intents = self.read_team(obs, allies)
        target, visible, waypoint, item_goal, command = self.target_and_route(obs, position, enemies, allies, intents)
        if me.get("my_rc_missile"):
            turn, speed, fire, thought = self.steer_remote(me, enemies), 0, False, "遥控转向"
        elif me.get("control_locked"):
            turn, speed, fire, thought = 0, 0, False, "特殊武器"
        else:
            (turn, speed, fire), dodge = self.move_options(obs, position, waypoint, target, visible, item_goal, allies)
            if fire and me["weapon"] == "mine":
                self.last_mine_tick = tick
            thought = "开火" if fire else "观察弹道" if dodge else "抢箱" if item_goal else "寻找射线" if target else "保持存活"
        self.last_pos = positions
        self.last_drive = speed
        action.update(left=turn < 0, right=turn > 0, forward=speed > 0, backward=speed < 0, fire=fire)
        if tick % 10 == 0:
            action["thought"] = thought
        if team is not None and allies and tick - self.last_say >= 5:
            if command != self.last_text or tick - self.last_say >= 16:
                action["say"] = command
                self.last_say, self.last_text = tick, command
            elif fire and tick - self.last_warning >= 13 and me["weapon"] in ("bullet", "laser", "gatling", "death_ray"):
                x, y = (round(v * 20) for v in position)
                heading = round(me["angle"] + turn) % 360
                action["say"] = f"lane {x} {y} {heading}"
                self.last_say = self.last_warning = tick
        return action


def main():
    bot = Bot()
    for line in sys.stdin.buffer:
        obs = json.loads(line)
        if obs.get("type") == "end":
            break
        if obs.get("type") == "tick":
            print(json.dumps(bot.act(obs), ensure_ascii=True, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
