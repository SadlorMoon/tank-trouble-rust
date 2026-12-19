"""Fast geometry in cell units, derived from the bundled arena rules."""

from collections import deque
import math


def direction(angle):
    radians = math.radians(angle)
    return math.sin(radians), -math.cos(radians)


def bearing(dx, dy):
    return math.degrees(math.atan2(dx, -dy))


def angle_error(goal, heading):
    return (goal - heading + 180) % 360 - 180


def squared(x, y):
    return x * x + y * y


class Maze:
    def __init__(self, info):
        self.scale = info["scale"]
        self.width = info["width"]
        self.height = info["height"]
        self.wall = info["wall_thickness"] / (2 * self.scale)
        self.vertical = set()
        self.horizontal = set()
        for x1, y1, x2, y2 in info["walls"]:
            x1, y1, x2, y2 = (round(v / self.scale) for v in (x1, y1, x2, y2))
            if x1 == x2:
                self.vertical.update((x1, y) for y in range(min(y1, y2), max(y1, y2)))
            if y1 == y2:
                self.horizontal.update((x, y1) for x in range(min(x1, x2), max(x1, x2)))
        self.neighbors = {}
        for x in range(self.width):
            for y in range(self.height):
                self.neighbors[x, y] = tuple(
                    (nx, ny) for nx, ny, barrier in (
                        (x-1, y, (x, y) in self.vertical), (x+1, y, (x+1, y) in self.vertical),
                        (x, y-1, (x, y) in self.horizontal), (x, y+1, (x, y+1) in self.horizontal),
                    ) if not barrier and 0 <= nx < self.width and 0 <= ny < self.height
                )
        self.routes = {}

    def point(self, entity):
        return entity["x"] / self.scale, entity["y"] / self.scale

    def cell(self, point):
        x, y = point
        return min(self.width - 1, max(0, int(x))), min(self.height - 1, max(0, int(y)))

    def paths(self, cell):
        if cell in self.routes:
            return self.routes[cell]
        frontier = deque([cell])
        routes = {cell: (0, cell)}
        while frontier:
            current = frontier.popleft()
            depth, first = routes[current]
            for following in self.neighbors[current]:
                if following not in routes:
                    routes[following] = (depth + 1, first if depth else following)
                    frontier.append(following)
        self.routes[cell] = routes
        return routes

    def blocked(self, x, y, margin=0.0):
        if not (0 < x < self.width and 0 < y < self.height):
            return True
        half = self.wall + margin
        wall_x, wall_y = int(x + 0.5), int(y + 0.5)
        near_x, near_y = abs(x - wall_x) <= half, abs(y - wall_y) <= half
        if near_x and ((wall_x, int(y)) in self.vertical or
                       (near_y and ((wall_x, wall_y-1) in self.vertical or (wall_x, wall_y) in self.vertical))):
            return True
        return near_y and ((int(x), wall_y) in self.horizontal or
                           (near_x and ((wall_x-1, wall_y) in self.horizontal or (wall_x, wall_y) in self.horizontal)))

    def hull_clear(self, x, y, fx, fy, front):
        for longitudinal in (front, -0.222):
            xx, yy = x + fx * longitudinal, y + fy * longitudinal
            if self.blocked(xx - fy * 0.168, yy + fx * 0.168) or self.blocked(xx + fy * 0.168, yy - fx * 0.168):
                return False
        return not self.blocked(x + fx * front, y + fy * front)

    def line_clear(self, x, y, dx, dy, length, margin=0.0):
        steps = max(1, math.ceil(length / 0.085))
        sx, sy = dx * length / steps, dy * length / steps
        for _ in range(steps):
            x, y = x + sx, y + sy
            if self.blocked(x, y, margin):
                return False
        return True

    def ricochet_step(self, x, y, vx, vy):
        if not self.blocked(x + vx, y + vy):
            return x + vx, y + vy, vx, vy
        reflect_x = not self.blocked(x - vx, y + vy)
        reflect_y = not self.blocked(x + vx, y - vy)
        if reflect_x or not reflect_y:
            vx = -vx
        if reflect_y or not reflect_x:
            vy = -vy
        if not self.blocked(x + vx, y + vy):
            x, y = x + vx, y + vy
        return x, y, vx, vy

    def reflected_ray(self, x, y, fx, fy):
        """Yield the legs of a four-cell laser preview."""
        if self.blocked(x, y):
            return
        resolution = 0.04
        vx, vy = fx * resolution, fy * resolution
        origin = (x, y)
        bounces = 0
        for _ in range(100):
            nx, ny, next_vx, next_vy = self.ricochet_step(x, y, vx, vy)
            if (next_vx, next_vy) != (vx, vy):
                yield origin, (vx / resolution, vy / resolution), math.hypot(x - origin[0], y - origin[1])
                origin = (x, y)
                bounces += 1
                if bounces >= 7:
                    return
            x, y, vx, vy = nx, ny, next_vx, next_vy
        yield origin, (vx / resolution, vy / resolution), math.hypot(x - origin[0], y - origin[1])

    def projectile_step(self, x, y, vx, vy, substeps):
        nx, ny = x + vx, y + vy
        if not self.blocked(nx, ny, 0.095):
            return nx, ny, vx, vy
        sx, sy = vx / substeps, vy / substeps
        for _ in range(substeps):
            x, y, sx, sy = self.ricochet_step(x, y, sx, sy)
        return x, y, sx * substeps, sy * substeps
