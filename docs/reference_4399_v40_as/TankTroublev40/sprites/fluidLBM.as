// Source: 4399_TankTroublev40.swf | DefineSprite 'fluidLBM' (cid=204, frames=1)

// --- Frame 1 ---
function init(dim) {
    inited = true;
    distrib = new Array(dim.x);
    old_distrib = new Array(dim.x);
    flags = new Array(dim.x);
    vel = new Array(dim.x);
    _reg1 = 0;
L_00113:
    if ((_reg1 < dim.x)) {
        distrib[_reg1] = new Array(dim.y);
        old_distrib[_reg1] = new Array(dim.y);
        flags[_reg1] = new Array(dim.y);
        vel[_reg1] = new Array(dim.y);
        _reg1 = (_reg1 + 1);
        goto L_00113;
    }
    center = {x: (dim.x / 2), y: (dim.y / 2)};
    radiusSq = (((dim.x / 2) - 2) * ((dim.x / 2) - 2));
    _reg2 = 0;
L_00381:
    if ((_reg2 < distrib[0].length)) {
        _reg1 = 0;
    L_00432:
        if ((_reg1 < distrib.length)) {
            if (((((_reg1 - center.x) * (_reg1 - center.x)) + ((_reg2 - center.y) * (_reg2 - center.y))) <= radiusSq)) {
                flags[_reg1][_reg2] = FLUID;
                particles[particles.length] = {x: (_reg1 - center.x), y: (_reg2 - center.y)};
            } else {
                flags[_reg1][_reg2] = BOUNDARY;
            }
            distrib[_reg1][_reg2] = new Array(Q);
            old_distrib[_reg1][_reg2] = new Array(Q);
            _reg3 = 0;
        L_00720:
            if ((_reg3 < Q)) {
                distrib[_reg1][_reg2][_reg3] = w[_reg3];
                old_distrib[_reg1][_reg2][_reg3] = w[_reg3];
                _reg3 = (_reg3 + 1);
                goto L_00720;
            }
            _reg1 = (_reg1 + 1);
            goto L_00432;
        }
        _reg2 = (_reg2 + 1);
        goto L_00381;
    }
}
function stream(inn, out) {
    _reg3 = 1;
L_00013:
    if ((_reg3 < (inn[0].length - 1))) {
        _reg2 = 1;
    L_00065:
        if ((_reg2 < (inn.length - 1))) {
            if ((flags[_reg2][_reg3] == FLUID)) {
                _reg1 = 0;
            L_00139:
                if ((_reg1 < Q)) {
                    _reg4 = {x: (_reg2 - e[_reg1].x), y: (_reg3 - e[_reg1].y)};
                    if ((flags[_reg4.x][_reg4.y] == BOUNDARY)) {
                        out[_reg2][_reg3][_reg1] = inn[_reg2][_reg3][e_opp[_reg1]];
                    } else {
                        out[_reg2][_reg3][_reg1] = inn[_reg4.x][_reg4.y][_reg1];
                    }
                    _reg1 = (_reg1 + 1);
                    goto L_00139;
                }
            }
            _reg2 = (_reg2 + 1);
            goto L_00065;
        }
        _reg3 = (_reg3 + 1);
        goto L_00013;
    }
}
function collision(inn) {
    _reg3 = 1;
L_00013:
    if ((_reg3 < (inn[0].length - 1))) {
        _reg2 = 1;
    L_00065:
        if ((_reg2 < (inn.length - 1))) {
            if ((flags[_reg2][_reg3] == FLUID)) {
                _reg7 = 0;
                _reg4 = 0;
            L_00156:
                if ((_reg4 < Q)) {
                    _reg7 = (_reg7 + inn[_reg2][_reg3][_reg4]);
                    _reg4 = (_reg4 + 1);
                    goto L_00156;
                }
                _reg1 = {x: 0, y: 0};
                _reg4 = 1;
            L_00264:
                if ((_reg4 < Q)) {
                    _reg1.x = (_reg1.x + (inn[_reg2][_reg3][_reg4] * e[_reg4].x));
                    _reg1.y = (_reg1.y + (inn[_reg2][_reg3][_reg4] * e[_reg4].y));
                    _reg4 = (_reg4 + 1);
                    goto L_00264;
                }
                if (((_reg2 == 5) && (_reg3 > 5))) {
                    _reg1.x = (_reg1.x + ((Math.random() * 0.1) * tau));
                } else {
                    if ((_reg2 == 5)) {
                        _reg1.x = (_reg1.x - ((Math.random() * 0.1) * tau));
                    }
                }
                vel[_reg2][_reg3] = _reg1;
                _reg9 = (_reg7 - (1.5 * ((_reg1.x * _reg1.x) + (_reg1.y * _reg1.y))));
                _reg4 = 0;
            L_00659:
                if ((_reg4 < Q)) {
                    _reg6 = ((_reg1.x * e[_reg4].x) + (_reg1.y * e[_reg4].y));
                    _reg8 = (w[_reg4] * ((_reg9 + (3 * _reg6)) + ((4.5 * _reg6) * _reg6)));
                    inn[_reg2][_reg3][_reg4] = (inn[_reg2][_reg3][_reg4] - ((1 / tau) * (inn[_reg2][_reg3][_reg4] - _reg8)));
                    _reg4 = (_reg4 + 1);
                    goto L_00659;
                }
            } else {
                vel[_reg2][_reg3] = {x: 0, y: 0};
            }
            _reg2 = (_reg2 + 1);
            goto L_00065;
        }
        _reg3 = (_reg3 + 1);
        goto L_00013;
    }
}
function advect() {
    _reg2 = 0;
L_00017:
    if ((_reg2 < particles.length)) {
        _reg1 = {x: Math.round((particles[_reg2].x + center.x)), y: Math.round((particles[_reg2].y + center.y))};
        _reg3 = {x: ((particles[_reg2].x + center.x) - _reg1.x), y: ((particles[_reg2].y + center.y) - _reg1.y)};
        particles[_reg2].x = (particles[_reg2].x + (((((vel[_reg1.x][_reg1.y].x * (1 - _reg3.x)) * (1 - _reg3.y)) + ((vel[(_reg1.x + 1)][_reg1.y].x * _reg3.x) * (1 - _reg3.y))) + ((vel[_reg1.x][(_reg1.y + 1)].x * (1 - _reg3.x)) * _reg3.y)) + ((vel[(_reg1.x + 1)][(_reg1.y + 1)].x * _reg3.x) * _reg3.y)));
        particles[_reg2].y = (particles[_reg2].y + (((((vel[_reg1.x][_reg1.y].y * (1 - _reg3.x)) * (1 - _reg3.y)) + ((vel[(_reg1.x + 1)][_reg1.y].y * _reg3.x) * (1 - _reg3.y))) + ((vel[_reg1.x][(_reg1.y + 1)].y * (1 - _reg3.x)) * _reg3.y)) + ((vel[(_reg1.x + 1)][(_reg1.y + 1)].y * _reg3.x) * _reg3.y)));
        if ((((particles[_reg2].x * particles[_reg2].x) + (particles[_reg2].y * particles[_reg2].y)) >= (radiusSq - 4))) {
            particles[_reg2].x = 0;
            particles[_reg2].y = 0;
        }
        _reg2 = (_reg2 + 1);
        goto L_00017;
    }
}
function display() {
    clear();
    _reg2 = 0;
L_00033:
    if ((_reg2 < particles.length)) {
        lineStyle((20 * (_root.SCALE / 50)), 16777215, 30);
        moveTo(((particles[_reg2].x * 8) * (_root.SCALE / 50)), ((particles[_reg2].y * 8) * (_root.SCALE / 50)));
        lineTo((((particles[_reg2].x * 8) * (_root.SCALE / 50)) + 1), ((particles[_reg2].y * 8) * (_root.SCALE / 50)));
        _reg2 = (_reg2 + 1);
        goto L_00033;
    }
}
var distrib;
var old_distrib;
var flags;
var vel;
var e = new Array({x: 0, y: 0}, {x: 1, y: 0}, {x: 1, y: 1}, {x: 0, y: 1}, {x: -1, y: 1}, {x: -1, y: 0}, {x: -1, y: -1}, {x: 0, y: -1}, {x: 1, y: -1});
var e_opp = new Array(0, 5, 6, 7, 8, 1, 2, 3, 4);
var w = new Array(0.444444, 0.111111, 0.027778, 0.111111, 0.027778, 0.111111, 0.027778, 0.111111, 0.027778);
var Q = 9;
var FLUID = 0;
var BOUNDARY = 1;
var dt = 10;
var viscosity = 0.02;
var omega = (2 / ((6 * viscosity) + 1));
var tau = (1 / omega);
var center;
var radiusSq;
var particles = new Array();
var inited = false;
onEnterFrame = function() {
    _reg1 = old_distrib;
    old_distrib = distrib;
    distrib = _reg1;
    stream(old_distrib, distrib);
    collision(distrib);
    advect();
    display();
};
