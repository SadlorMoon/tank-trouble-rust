// Source: 4399_TankTroublev40.swf | DefineSprite 'shieldGraphic' (cid=271, frames=1)

// --- Frame 1 ---
function init() {
    inited = true;
    center = {x: owner.x, y: owner.y};
    _reg2 = {x: 0, y: 0};
    hexagons = new Array(SIZE);
    _reg3 = 0;
L_00121:
    if ((_reg3 < SIZE)) {
        hexagons[_reg3] = new Array(SIZE);
        _reg3 = (_reg3 + 1);
        goto L_00121;
    }
    _reg3 = 0;
L_00195:
    if ((_reg3 < SIZE)) {
        _reg1 = 0;
    L_00227:
        if ((_reg1 < SIZE)) {
            _reg2.x = (((center.x - (((SIZE - 1) / 2) * HEXSIZE)) + (_reg3 * HEXSIZE)) + (((_reg1 % 2) != 1) ? ((0 - HEXSIZE) / 4) : (HEXSIZE / 4)));
            _reg2.y = ((center.y - (((SIZE - 1) / 2) * (HEXSIZE * 0.85))) + (_reg1 * (HEXSIZE * 0.85)));
            hexagons[_reg3][_reg1] = {x: _reg2.x, y: _reg2.y, size: 0, shake: 0, impactNum: 0};
            _reg1 = (_reg1 + 1);
            goto L_00227;
        }
        _reg3 = (_reg3 + 1);
        goto L_00195;
    }
}
function impact(x, y, impactNum) {
    _reg7 = 10000;
    _reg11 = undefined;
    _reg6 = 0;
L_00039:
    if ((_reg6 < SIZE)) {
        _reg4 = 0;
    L_00071:
        if ((_reg4 < SIZE)) {
            _reg3 = hexagons[_reg6][_reg4];
            _reg5 = (((_reg3.x - x) * (_reg3.x - x)) + ((_reg3.y - y) * (_reg3.y - y)));
            if ((_reg5 < _reg7)) {
                _reg7 = _reg5;
                _reg11 = _reg3;
            }
            _reg4 = (_reg4 + 1);
            goto L_00071;
        }
        _reg6 = (_reg6 + 1);
        goto L_00039;
    }
    _reg11.shake = 5;
    _reg11.impactNum = impactNum;
    _reg8 = 0;
L_00283:
    if ((_reg8 < 50)) {
        p = _root.game.createEmptyMovieClip(("particle-" + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
        _reg9 = (Math.random() * 360);
        _reg10 = ((3 * (0.5 + (2 * Math.random()))) * (_root.SCALE / 50));
        p.lineStyle((((Math.random() * 2) + 1) * (_root.SCALE / 50)), shieldColor);
        p.moveTo(0, 0);
        p.lineTo(1, 0);
        p.xspeed = (Math.cos(_reg9) * _reg10);
        p.yspeed = (Math.sin(_reg9) * _reg10);
        p.x = (x + p.xspeed);
        p.y = (y + p.yspeed);
        p._x = p.x;
        p._y = p.y;
        p.lifetime = 12;
        p.alpha = 20;
        p.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            this._alpha = this.alpha;
            this.xspeed = (this.xspeed * 0.9);
            this.yspeed = (this.yspeed * 0.9);
            this.lifetime = (this.lifetime - 1);
            if ((this.lifetime <= 0)) {
                this.alpha = (this.alpha - 2);
            }
            if ((this.alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg8 = (_reg8 + 1);
        goto L_00283;
    }
}
var hexagons;
var firstRowEven = true;
var inited = false;
var center;
var shieldColor = shield.shieldColor;
/* expr */ "SIZE";
/* expr */ 8;
L_02179:
var "" = undefined;
var HEXSIZE = (20 * (_root.SCALE / 50));
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (!(inited)) {
        return;
    }
    _reg8 = 0;
L_00054:
    if ((_reg8 < SIZE)) {
        _reg5 = 0;
    L_00086:
        if ((_reg5 < SIZE)) {
            _reg2 = hexagons[_reg8][_reg5];
            _root.game.mazebg.localToGlobal(_reg2);
            if (shield.hitTest(_reg2.x, _reg2.y, true)) {
                _root.game.globalToLocal(_reg2);
                _reg2.size = Math.min((_reg2.size + (0.2 * HEXSIZE)), HEXSIZE);
            } else {
                _root.game.globalToLocal(_reg2);
                _reg2.size = Math.max((_reg2.size - (0.1 * HEXSIZE)), 0);
            }
            _reg2.shake = Math.max((_reg2.shake - 1), 0);
            if (((_reg2.shake > 0) && (_reg2.shake < 3))) {
                if ((hexagons[(_reg8 - 1)][_reg5].impactNum < _reg2.impactNum)) {
                    hexagons[(_reg8 - 1)][_reg5].shake = 5;
                    hexagons[(_reg8 - 1)][_reg5].impactNum = _reg2.impactNum;
                }
                if ((hexagons[(_reg8 + 1)][_reg5].impactNum < _reg2.impactNum)) {
                    hexagons[(_reg8 + 1)][_reg5].shake = 5;
                    hexagons[(_reg8 + 1)][_reg5].impactNum = _reg2.impactNum;
                }
                _reg3 = (((_reg5 % 2) != (!(firstRowEven) ? 0 : 1)) ? -1 : 0);
                if ((hexagons[(_reg8 + _reg3)][(_reg5 - 1)].impactNum < _reg2.impactNum)) {
                    hexagons[(_reg8 + _reg3)][(_reg5 - 1)].shake = 5;
                    hexagons[(_reg8 + _reg3)][(_reg5 - 1)].impactNum = _reg2.impactNum;
                }
                if ((hexagons[((_reg8 + 1) + _reg3)][(_reg5 - 1)].impactNum < _reg2.impactNum)) {
                    hexagons[((_reg8 + 1) + _reg3)][(_reg5 - 1)].shake = 5;
                    hexagons[((_reg8 + 1) + _reg3)][(_reg5 - 1)].impactNum = _reg2.impactNum;
                }
                if ((hexagons[(_reg8 + _reg3)][(_reg5 + 1)].impactNum < _reg2.impactNum)) {
                    hexagons[(_reg8 + _reg3)][(_reg5 + 1)].shake = 5;
                    hexagons[(_reg8 + _reg3)][(_reg5 + 1)].impactNum = _reg2.impactNum;
                }
                if ((hexagons[((_reg8 + 1) + _reg3)][(_reg5 + 1)].impactNum < _reg2.impactNum)) {
                    hexagons[((_reg8 + 1) + _reg3)][(_reg5 + 1)].shake = 5;
                    hexagons[((_reg8 + 1) + _reg3)][(_reg5 + 1)].impactNum = _reg2.impactNum;
                }
            }
            _reg5 = (_reg5 + 1);
            goto L_00086;
        }
        _reg8 = (_reg8 + 1);
        goto L_00054;
    }
    if (((owner.x - center.x) >= HEXSIZE)) {
        _reg11 = hexagons.shift();
        hexagons[(SIZE - 1)] = _reg11;
        _reg5 = 0;
    L_01455:
        if ((_reg5 < SIZE)) {
            hexagons[(SIZE - 1)][_reg5].x = (hexagons[(SIZE - 2)][_reg5].x + HEXSIZE);
            hexagons[(SIZE - 1)][_reg5].y = hexagons[(SIZE - 2)][_reg5].y;
            hexagons[(SIZE - 1)][_reg5].size = 0;
            hexagons[(SIZE - 1)][_reg5].shake = 0;
            _reg5 = (_reg5 + 1);
            goto L_01455;
        }
        center.x = (center.x + HEXSIZE);
    } else {
        if (((owner.x - center.x) <= (0 - HEXSIZE))) {
            _reg12 = hexagons.pop();
            hexagons.unshift(_reg12);
            _reg5 = 0;
        L_01854:
            if ((_reg5 < SIZE)) {
                hexagons[0][_reg5].x = (hexagons[1][_reg5].x - HEXSIZE);
                hexagons[0][_reg5].y = hexagons[1][_reg5].y;
                hexagons[0][_reg5].size = 0;
                hexagons[0][_reg5].shake = 0;
                _reg5 = (_reg5 + 1);
                goto L_01854;
            }
            center.x = (center.x - HEXSIZE);
        }
    }
    if (((owner.y - center.y) >= (HEXSIZE * 0.85))) {
        _reg8 = 0;
    L_02179:
        if ((_reg8 < SIZE)) {
            _reg9 = hexagons[_reg8].shift();
            hexagons[_reg8][(SIZE - 1)] = _reg9;
            hexagons[_reg8][(SIZE - 1)].x = (hexagons[_reg8][(SIZE - 2)].x + (((SIZE % 2) != (!(firstRowEven) ? 0 : 1)) ? ((0 - HEXSIZE) / 2) : (HEXSIZE / 2)));
            hexagons[_reg8][(SIZE - 1)].y = (hexagons[_reg8][(SIZE - 2)].y + (HEXSIZE * 0.85));
            hexagons[_reg8][(SIZE - 1)].size = 0;
            hexagons[_reg8][(SIZE - 1)].shake = 0;
            _reg8 = (_reg8 + 1);
            goto L_02179;
        }
        center.y = (center.y + (HEXSIZE * 0.85));
        firstRowEven = !(firstRowEven);
    } else {
        if (((owner.y - center.y) <= ((0 - HEXSIZE) * 0.85))) {
            _reg8 = 0;
        L_02749:
            if ((_reg8 < SIZE)) {
                _reg10 = hexagons[_reg8].pop();
                hexagons[_reg8].unshift(_reg10);
                hexagons[_reg8][0].x = (hexagons[_reg8][1].x + (!(firstRowEven) ? ((0 - HEXSIZE) / 2) : (HEXSIZE / 2)));
                hexagons[_reg8][0].y = (hexagons[_reg8][1].y - (HEXSIZE * 0.85));
                hexagons[_reg8][0].size = 0;
                hexagons[_reg8][0].shake = 0;
                _reg8 = (_reg8 + 1);
                goto L_02749;
            }
            center.y = (center.y - (HEXSIZE * 0.85));
            firstRowEven = !(firstRowEven);
        }
    }
    clear();
    _reg8 = 0;
L_03189:
    if ((_reg8 < SIZE)) {
        _reg5 = 0;
    L_03221:
        if ((_reg5 < SIZE)) {
            _reg2 = hexagons[_reg8][_reg5];
            lineStyle(1, 5592405, 50);
            beginFill(shieldColor, 50);
            _reg6 = ((Math.random() * (_root.SCALE / 50)) - ((_root.SCALE / 50) / 2));
            _reg7 = ((Math.random() * (_root.SCALE / 50)) - ((_root.SCALE / 50) / 2));
            moveTo((_reg2.x + (_reg2.shake * _reg6)), ((_reg2.y + (_reg2.shake * _reg7)) + (_reg2.size / 2)));
            _reg4 = 0;
        L_03544:
            if ((_reg4 < 7)) {
                lineTo(((_reg2.x + (_reg2.shake * _reg6)) + ((Math.sin((((_reg4 / 6) * 2) * 3.141593)) * _reg2.size) / 2)), ((_reg2.y + (_reg2.shake * _reg7)) + ((Math.cos((((_reg4 / 6) * 2) * 3.141593)) * _reg2.size) / 2)));
                _reg4 = (_reg4 + 1);
                goto L_03544;
            }
            _reg5 = (_reg5 + 1);
            goto L_03221;
        }
        _reg8 = (_reg8 + 1);
        goto L_03189;
    }
};
