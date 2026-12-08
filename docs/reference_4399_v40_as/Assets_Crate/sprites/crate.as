// Source: 4399_Assets_Crate.swf | DefineSprite 'crate' (cid=13, frames=11)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, false)) {
        return true;
    }
    return false;
}
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    _reg3 = 0;
L_00036:
    if ((_reg3 < _root.TANKS)) {
        if ((_root.game[("tank" + _reg3)].alive && (((hitCheck(_root.game[("tank" + _reg3)], {x: -10, y: -10}) || hitCheck(_root.game[("tank" + _reg3)], {x: -10, y: 10})) || hitCheck(_root.game[("tank" + _reg3)], {x: 10, y: 10})) || hitCheck(_root.game[("tank" + _reg3)], {x: 10, y: -10})))) {
            if ((_root.game[("tank" + _reg3)].currentWeapon != "bullet")) {
            } else {
                if (_root.soundOn) {
                    _root.soundClick.start();
                }
                _root.setWeapon(_root.game[("tank" + _reg3)], weapon);
                _root.numberOfCrates = (_root.numberOfCrates - 1);
                _root.reachable[pos].used = false;
                this.removeMovieClip();
            }
        }
        _reg3 = (_reg3 + 1);
        goto L_00036;
    }
    _xscale = (_xscale + scaleSpeed);
    _yscale = (_yscale + scaleSpeed);
    if ((_xscale > targetScale)) {
        scaleSpeed = (scaleSpeed - scaleSpeedDiff);
    }
    if (((((_xscale - targetScale) < 0) && (scaleSpeed < 0)) && !(landed))) {
        if (_root.soundOn) {
            _root.soundCrateLand.start();
        }
        rotSpeed = 0;
        scaleSpeed = 0;
        _xscale = targetScale;
        _yscale = targetScale;
        landed = true;
        _reg4 = 0;
    L_00794:
        if ((_reg4 < _root.NUMBEROFDUSTCLOUDS)) {
            _root.game.mazebg.createEmptyMovieClip(((("dust" + _root.numberOfCrates) + "-") + _reg4), _root.game.mazebg.getNextHighestDepth());
            s = _root.game.mazebg[((("dust" + _root.numberOfCrates) + "-") + _reg4)];
            this.swapDepths(s);
            s.lineStyle((10 * (_root.SCALE / 50)), 11184810, (40 + random(20)));
            s.moveTo(0, 0);
            s.lineTo(0, 1);
            s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
            s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
            s.x = ((_x + (s.xspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
            s.y = ((_y + (s.yspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
            s._x = s.x;
            s._y = s.y;
            s.onEnterFrame = function() {
                if (_root.frozen) {
                    return;
                }
                this._xscale = (this._xscale + 2);
                this._yscale = (this._yscale + 2);
                this._alpha = (this._alpha - (4 - (Math.random() * 2)));
                this.xspeed = (this.xspeed * 0.85);
                this.yspeed = (this.yspeed * 0.85);
                this.x = (this.x + this.xspeed);
                this.y = (this.y + this.yspeed);
                this._x = this.x;
                this._y = this.y;
                if ((this._alpha <= 0)) {
                    this.removeMovieClip();
                }
            };
            _reg4 = (_reg4 + 1);
            goto L_00794;
        }
    }
};
