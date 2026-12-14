'use strict';

const DEGREES = Math.PI / 180;
const SIN = Array.from({ length: 360 }, (_, angle) => Math.sin(angle * DEGREES));
const COS = Array.from({ length: 360 }, (_, angle) => Math.cos(angle * DEGREES));
const PROBE_SCALE = 0.55 / 100;

const FRONT = [-30.5, -40.5, -15.25, -40.5, 15.25, -40.5, 30.5, -40.5];
const REAR = [-30.5, 40.5, -15.25, 40.5, 0, 40.5, 15.25, 40.5, 30.5, 40.5];
const SIDES = [30.5, -27, 30.5, -13.5, 30.5, 0, 30.5, 13.5, 30.5, 27,
    -30.5, -27, -30.5, -13.5, -30.5, 0, -30.5, 13.5, -30.5, 27];

const PROBES = {
    bullet: [-7.5, -53.28125, 7.5, -53.28125],
    laser: [-22.593, -48.6, 22.593, -48.6, -15.25, -48.6, 15.25, -48.6,
        0, -62.891, 0, -49.219],
    frag: [-7.5, -55, 7.5, -55],
    gatling: [-7.5, -58.203, 7.5, -58.203],
    homing: [-7.5, -60.534, 7.5, -60.534],
    remote: [-7.5, -68.062, 7.5, -68.062],
    remote_empty: [0, -40.5],
    death_ray: [-7.5, -50.309, 7.5, -50.309],
    mine: [-9.55, -34.513, 9.55, -34.513],
    el_toro: [0, -40.5, -35.8, -51.184, 35.8, -51.184],
};

function normalize(angle) {
    angle %= 360;
    return angle < 0 ? angle + 360 : angle;
}

function sine(angle) {
    return SIN[angle] ?? Math.sin(angle * DEGREES);
}

function cosine(angle) {
    return COS[angle] ?? Math.cos(angle * DEGREES);
}

class ArenaGeometry {
    constructor(maze) {
        this.width = maze.width;
        this.height = maze.height;
        this.scale = maze.scale ?? Math.min(692 / (maze.width + 0.125), 400 / (maze.height + 0.125));
        this.halfWall = (maze.wall_thickness ?? 2 * Math.floor(this.scale / 16)) / 2;
        this.unit = this.scale / 50;
        this.walls = [];
        this.cells = Array.from({ length: this.width * this.height }, () => []);
        this.horizontal = new Uint8Array(this.width * (this.height + 1));
        this.vertical = new Uint8Array((this.width + 1) * this.height);
        this.frontProbes = {};
        this.fullProbes = {};

        const size = this.scale * PROBE_SCALE;
        this.rearProbes = REAR.map(value => value * size);
        for (const [weapon, points] of Object.entries(PROBES)) {
            this.frontProbes[weapon] = FRONT.concat(points).map(value => value * size);
            this.fullProbes[weapon] = this.frontProbes[weapon].concat(this.rearProbes, SIDES.map(value => value * size));
        }

        const scale = this.scale;
        const wallKeys = new Set();
        const allWalls = maze.walls.concat([
            [0, 0, this.width * scale, 0],
            [0, this.height * scale, this.width * scale, this.height * scale],
            [0, 0, 0, this.height * scale],
            [this.width * scale, 0, this.width * scale, this.height * scale],
        ]);
        for (let i = 0; i < allWalls.length; i++) {
            const [x, y, gx, gy] = allWalls[i];
            const col = Math.round(Math.min(x, gx) / scale);
            const row = Math.round(Math.min(y, gy) / scale);
            const endCol = Math.round(Math.max(x, gx) / scale);
            const endRow = Math.round(Math.max(y, gy) / scale);
            if (row === endRow && col < endCol) {
                for (let c = col; c < endCol; c++) {
                    const index = row * this.width + c;
                    if (i >= maze.walls.length && !this.horizontal[index]) {
                        this.addWall(c * scale, y, (c + 1) * scale, y, wallKeys);
                    }
                    this.horizontal[index] = 1;
                }
            } else if (col === endCol && row < endRow) {
                for (let r = row; r < endRow; r++) {
                    const index = r * (this.width + 1) + col;
                    if (i >= maze.walls.length && !this.vertical[index]) {
                        this.addWall(x, r * scale, x, (r + 1) * scale, wallKeys);
                    }
                    this.vertical[index] = 1;
                }
            }
            if (i < maze.walls.length) this.addWall(x, y, gx, gy, wallKeys);
        }

        this.leftBound = -this.halfWall;
        this.topBound = -this.halfWall;
        this.rightBound = (this.halfWall > 0 ? Math.floor(this.width * scale) : this.width * scale) + this.halfWall;
        this.bottomBound = (this.halfWall > 0 ? Math.floor(this.height * scale) : this.height * scale) + this.halfWall;
    }

    addWall(x, y, gx, gy, wallKeys) {
        const half = this.halfWall;
        if (half > 0) {
            x = Math.floor(x);
            y = Math.floor(y);
            gx = Math.floor(gx);
            gy = Math.floor(gy);
        }
        const x1 = Math.min(x, gx) - half;
        const y1 = Math.min(y, gy) - half;
        const x2 = Math.max(x, gx) + half;
        const y2 = Math.max(y, gy) + half;
        const key = `${x1},${y1},${x2},${y2}`;
        if (wallKeys.has(key)) return;
        wallKeys.add(key);
        const wall = { x1, y1, x2, y2 };
        this.walls.push(wall);
        const left = Math.max(0, Math.min(this.width - 1, Math.floor(x1 / this.scale)));
        const right = Math.max(0, Math.min(this.width - 1, Math.floor(x2 / this.scale)));
        const top = Math.max(0, Math.min(this.height - 1, Math.floor(y1 / this.scale)));
        const bottom = Math.max(0, Math.min(this.height - 1, Math.floor(y2 / this.scale)));
        for (let row = top; row <= bottom; row++) {
            for (let col = left; col <= right; col++) {
                this.cells[row * this.width + col].push(wall);
            }
        }
    }

    blocked(x, y) {
        if (x < this.leftBound || x > this.rightBound || y < this.topBound || y > this.bottomBound) return false;
        const col = Math.max(0, Math.min(this.width - 1, Math.floor(x / this.scale)));
        const row = Math.max(0, Math.min(this.height - 1, Math.floor(y / this.scale)));
        const walls = this.cells[row * this.width + col];
        for (let i = 0; i < walls.length; i++) {
            const wall = walls[i];
            if (x >= wall.x1 && x <= wall.x2 && y >= wall.y1 && y <= wall.y2) return true;
        }
        return false;
    }

    blockedCell(x, y, nx, ny) {
        if (nx < 0 || nx >= this.width || ny < 0 || ny >= this.height) return true;
        if (ny === y && Math.abs(nx - x) === 1) {
            return this.vertical[y * (this.width + 1) + Math.max(x, nx)] !== 0;
        }
        if (nx === x && Math.abs(ny - y) === 1) {
            return this.horizontal[Math.max(y, ny) * this.width + x] !== 0;
        }
        return true;
    }

    clear(x, y, gx, gy) {
        const dx = gx - x;
        const dy = gy - y;
        const left = Math.min(x, gx);
        const right = Math.max(x, gx);
        const top = Math.min(y, gy);
        const bottom = Math.max(y, gy);
        const col = Math.floor(left / this.scale);
        const row = Math.floor(top / this.scale);
        const walls = col >= 0 && col < this.width && row >= 0 && row < this.height
            && right < (col + 1) * this.scale && bottom < (row + 1) * this.scale
            ? this.cells[row * this.width + col] : this.walls;
        const inverseX = dx === 0 ? 0 : 1 / dx;
        const inverseY = dy === 0 ? 0 : 1 / dy;
        for (let i = 0; i < walls.length; i++) {
            const wall = walls[i];
            if (right < wall.x1 || left > wall.x2 || bottom < wall.y1 || top > wall.y2) continue;
            const enterX = dx === 0 ? 0 : ((dx > 0 ? wall.x1 : wall.x2) - x) * inverseX;
            const exitX = dx === 0 ? 1 : ((dx > 0 ? wall.x2 : wall.x1) - x) * inverseX;
            const enterY = dy === 0 ? 0 : ((dy > 0 ? wall.y1 : wall.y2) - y) * inverseY;
            const exitY = dy === 0 ? 1 : ((dy > 0 ? wall.y2 : wall.y1) - y) * inverseY;
            if (Math.max(0, enterX, enterY) <= Math.min(1, exitX, exitY)) return false;
        }
        return true;
    }

    advance(x, y, vx, vy, steps = 7) {
        let dx = vx / steps;
        let dy = vy / steps;
        let bounced = false;
        for (let step = 0; step < steps; step++) {
            if (this.blocked(x + dx, y + dy)) {
                bounced = true;
                const reflectX = !this.blocked(x - dx, y + dy);
                const reflectY = !this.blocked(x + dx, y - dy);
                if (reflectX || !reflectY) dx = -dx;
                if (reflectY || !reflectX) dy = -dy;
            }
            x += dx;
            y += dy;
        }
        return [x, y, dx * steps, dy * steps, bounced];
    }

    poseBlocked(x, y, angle, probes) {
        const sin = sine(angle);
        const cos = cosine(angle);
        for (let i = 0; i < probes.length; i += 2) {
            const px = probes[i];
            const py = probes[i + 1];
            if (this.blocked(x + px * cos - py * sin, y + px * sin + py * cos)) return true;
        }
        return false;
    }

    drive(x, y, angle, move, turn, weapon = 'bullet') {
        const full = this.fullProbes[weapon] ?? this.fullProbes.bullet;
        const leading = move > 0 ? (this.frontProbes[weapon] ?? this.frontProbes.bullet) : this.rearProbes;
        const speed = move > 0 ? 4 * this.unit : move < 0 ? -2.5 * this.unit : 0;
        const rotation = turn * 2;
        const distance = speed / 5;
        let gx = x;
        let gy = y;
        let heading = normalize(angle + rotation * 5);
        if (speed && rotation) {
            for (let step = 1; step <= 5; step++) {
                const direction = normalize(angle + rotation * step);
                gx += distance * sine(direction);
                gy -= distance * cosine(direction);
            }
        } else if (speed) {
            gx += speed * sine(heading);
            gy -= speed * cosine(heading);
        }

        if (!this.poseBlocked(gx, gy, heading, full)) {
            const snapped = (Math.floor((heading + 5) / 10) * 10) % 360;
            if (snapped !== heading && !this.poseBlocked(gx, gy, snapped, full)) heading = snapped;
            return [gx, gy, heading];
        }

        heading = normalize(angle);
        let moveBlocked = false;
        for (let step = 0; step < 5; step++) {
            const turned = normalize(heading + rotation);
            if (rotation && !this.poseBlocked(x, y, turned, full)) heading = turned;
            if (!distance) continue;
            const nx = x + distance * sine(heading);
            const ny = y - distance * cosine(heading);
            if (!this.poseBlocked(nx, ny, heading, leading)) {
                x = nx;
                y = ny;
                moveBlocked = false;
            } else {
                moveBlocked = true;
            }
        }

        // The runtime's small wall deflection can use either random direction. Use
        // an available half-step only when the original translation was blocked.
        if (moveBlocked) {
            const left = normalize(heading - 1);
            const right = normalize(heading + 1);
            if (turn < 0 && !this.poseBlocked(x, y, left, full)) heading = left;
            else if (turn > 0 && !this.poseBlocked(x, y, right, full)) heading = right;
        }
        return [x, y, heading];
    }
}

module.exports = { ArenaGeometry };
