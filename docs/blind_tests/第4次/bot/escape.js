'use strict';

const MAX_DEPTH = 16;
const BEAM_WIDTH = 16;
const HARD_RISK = 115;
const ACTIONS = [
    [0, 0], [1, 0], [-1, 0],
    [0, -1], [0, 1], [1, -1], [1, 1], [-1, -1], [-1, 1],
];

function comparePlans(a, b) {
    return a.priority - b.priority || a.risk - b.risk || a.order - b.order;
}

function measureBase(pose, shape, geo, hazardCost, base, horizon) {
    let at = pose;
    let risk = 0;
    for (let t = 1; t <= horizon; t++) {
        at = base.path[t] ?? geo.drive(at[0], at[1], at[2], base.move, 0, shape);
        const stepRisk = hazardCost(at, t);
        risk += stepRisk;
        if (stepRisk >= HARD_RISK) return { firstHit: t, risk };
    }
    return null;
}

function escape({ pose, shape, target, geo, hazardCost, base, depth = base.path.length - 1 }) {
    const horizon = Math.min(MAX_DEPTH, Math.floor(depth));
    if (!(horizon >= 1)) return null;
    const baseline = measureBase(pose, shape, geo, hazardCost, base, horizon);
    if (!baseline) return null;

    const root = { pose, risk: 0, guidance: 0, parent: null, first: null };
    const positionBins = 1 / (geo.scale * 0.03);
    let frontier = [root];
    let survivor = null;
    let bestHit = null;
    let hitAt = 0;
    let order = 0;

    for (let t = 1; t <= horizon; t++) {
        const nextStates = new Map();
        for (const state of frontier) {
            for (const keys of ACTIONS) {
                const [move, turn] = keys;
                const [x, y, angle] = state.pose;
                const next = geo.drive(x, y, angle, move, turn, shape);
                const stepRisk = hazardCost(next, t);
                const risk = state.risk + stepRisk;
                const first = state.first ?? keys;
                if (stepRisk >= HARD_RISK) {
                    if (t > hitAt || (t === hitAt && risk < bestHit.risk)) {
                        hitAt = t;
                        bestHit = { pose: next, risk, parent: state, first };
                    }
                    continue;
                }

                const guidance = state.guidance + (target
                    ? 1.5 * Math.hypot(next[0] - target[0], next[1] - target[1]) / geo.scale
                    : 0.18 * Number(move !== 0) + 0.06 * Number(turn !== 0));
                const changesAction = first[0] !== base.move || first[1] !== base.turn;
                const candidate = {
                    pose: next, risk, guidance, parent: state, first,
                    priority: risk + guidance + (changesAction ? 0.06 : 0),
                    order: order++,
                };
                const bucket = `${Math.round(next[0] * positionBins)},${Math.round(next[1] * positionBins)},${Math.round(next[2] / 10) % 36}`;
                const retained = nextStates.get(bucket);
                if (!retained || comparePlans(candidate, retained) < 0) nextStates.set(bucket, candidate);
            }
        }
        if (nextStates.size === 0) break;
        frontier = Array.from(nextStates.values()).sort(comparePlans).slice(0, BEAM_WIDTH);
        if (t === horizon) survivor = frontier[0];
    }

    const winner = survivor ?? bestHit;
    const firstHit = survivor ? horizon + 1 : hitAt;
    const riskSaved = baseline.risk - winner.risk;
    if (firstHit < baseline.firstHit || (firstHit === baseline.firstHit && riskSaved < 1)) return null;

    // After a projected lethal hit the tank stops contributing new positions.
    const path = Array(horizon + 1).fill(winner.pose);
    let state = winner;
    for (let t = survivor ? horizon : hitAt; t >= 0; t--) {
        path[t] = state.pose;
        state = state.parent;
    }
    const [move, turn] = winner.first;
    return { move, turn, path, score: base.score + Math.max(0, riskSaved), risk: winner.risk };
}

module.exports = { escape };
