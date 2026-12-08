// Source: 4399_TankTroublev40.swf | DefineSprite 'fluidDiffuse' (cid=203, frames=1)

// --- Frame 1 ---
function init(dim) {
    inited = true;
    dens = new Array(dim.x);
    old_dens = new Array(dim.x);
    flags = new Array(dim.x);
    _reg1 = 0;
L_00091:
    if ((_reg1 < dim.x)) {
        dens[_reg1] = new Array(dim.y);
        old_dens[_reg1] = new Array(dim.y);
        flags[_reg1] = new Array(dim.y);
        _reg1 = (_reg1 + 1);
        goto L_00091;
    }
    center = {x: (dim.x / 2), y: (dim.y / 2)};
    radiusSq = (((dim.x / 2) - 2) * ((dim.x / 2) - 2));
    _reg2 = 0;
L_00331:
    if ((_reg2 < dens[0].length)) {
        _reg1 = 0;
    L_00382:
        if ((_reg1 < dens.length)) {
            if (((((_reg1 - center.x) * (_reg1 - center.x)) + ((_reg2 - center.y) * (_reg2 - center.y))) <= radiusSq)) {
                flags[_reg1][_reg2] = FLUID;
            } else {
                flags[_reg1][_reg2] = BOUNDARY;
            }
            dens[_reg1][_reg2] = 0;
            old_dens[_reg1][_reg2] = 0;
            _reg1 = (_reg1 + 1);
            goto L_00382;
        }
        _reg2 = (_reg2 + 1);
        goto L_00331;
    }
}
function diffuse(inn, out) {
    _reg5 = (dt * viscosity);
    _reg6 = 0;
L_00035:
    if ((_reg6 < 2)) {
        _reg3 = 1;
    L_00065:
        if ((_reg3 < (inn[0].length - 1))) {
            _reg1 = 1;
        L_00117:
            if ((_reg1 < (inn.length - 1))) {
                if ((flags[_reg1][_reg3] == FLUID)) {
                    out[_reg1][_reg3] = ((inn[_reg1][_reg3] + (_reg5 * (((out[(_reg1 + 1)][_reg3] + out[(_reg1 - 1)][_reg3]) + out[_reg1][(_reg3 + 1)]) + out[_reg1][(_reg3 - 1)]))) / (1 + (4 * _reg5)));
                }
                _reg1 = (_reg1 + 1);
                goto L_00117;
            }
            _reg3 = (_reg3 + 1);
            goto L_00065;
        }
        _reg3 = 1;
    L_00349:
        if ((_reg3 < (inn[0].length - 1))) {
            _reg1 = 1;
        L_00401:
            if ((_reg1 < (inn.length - 1))) {
                if ((flags[_reg1][_reg3] == BOUNDARY)) {
                    out[_reg1][_reg3] = getBoundary(out, _reg1, _reg3);
                }
                _reg1 = (_reg1 + 1);
                goto L_00401;
            }
            _reg3 = (_reg3 + 1);
            goto L_00349;
        }
        _reg6 = (_reg6 + 1);
        goto L_00035;
    }
}
function getBoundary(inn, x, y) {
    _reg2 = 0;
    _reg1 = 0;
    if ((flags[(x - 1)][y] == FLUID)) {
        _reg2 = (_reg2 + 1);
        _reg1 = (_reg1 + inn[(x - 1)][y]);
    }
    if ((flags[(x + 1)][y] == FLUID)) {
        _reg2 = (_reg2 + 1);
        _reg1 = (_reg1 + inn[(x + 1)][y]);
    }
    if ((flags[x][(y - 1)] == FLUID)) {
        _reg2 = (_reg2 + 1);
        _reg1 = (_reg1 + inn[x][(y - 1)]);
    }
    if ((flags[x][(y + 1)] == FLUID)) {
        _reg2 = (_reg2 + 1);
        _reg1 = (_reg1 + inn[x][(y + 1)]);
    }
    if ((_reg2 == 0)) {
        return 0;
    }
    return (_reg1 / _reg2);
}
function display() {
    clear();
    _reg3 = 0;
L_00033:
    if ((_reg3 < dens[0].length)) {
        _reg2 = 0;
    L_00084:
        if ((_reg2 < dens.length)) {
            if ((flags[_reg2][_reg3] == FLUID)) {
                lineStyle((4 * (_root.SCALE / 50)), 16711680, (10 * dens[_reg2][_reg3]));
                moveTo((((_reg2 - center.x) * 4) * (_root.SCALE / 50)), (((_reg3 - center.y) * 4) * (_root.SCALE / 50)));
                lineTo(((((_reg2 - center.x) * 4) * (_root.SCALE / 50)) + 1), (((_reg3 - center.y) * 4) * (_root.SCALE / 50)));
            }
            _reg2 = (_reg2 + 1);
            goto L_00084;
        }
        _reg3 = (_reg3 + 1);
        goto L_00033;
    }
}
var dens;
var old_dens;
var flags;
var FLUID = 0;
var BOUNDARY = 1;
var dt = 1;
var viscosity = 0.1;
var center;
var radiusSq;
var inited = false;
onEnterFrame = function() {
    _reg1 = old_dens;
    old_dens = dens;
    dens = _reg1;
    diffuse(old_dens, dens);
    display();
};
