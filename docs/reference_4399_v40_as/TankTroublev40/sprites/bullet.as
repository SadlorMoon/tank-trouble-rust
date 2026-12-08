// Source: 4399_TankTroublev40.swf | DefineSprite 'bullet' (cid=212, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    i = 0;
L_00034:
    if ((i < _root.BULLETHITCHECKINTERVALS)) {
        previousX = x;
        previousY = y;
        x = (x + xSpeed);
        y = (y + ySpeed);
        _x = x;
        _y = y;
        if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
            if (_root.soundOn) {
                _root[("soundBounce" + random(2))].start();
            }
            x = previousX;
            y = previousY;
            x = (x - xSpeed);
            y = (y + ySpeed);
            _x = x;
            _y = y;
            if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                hitOnXInvert = true;
            } else {
                hitOnXInvert = false;
            }
            x = previousX;
            y = previousY;
            x = (x + xSpeed);
            y = (y - ySpeed);
            _x = x;
            _y = y;
            if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                hitOnYInvert = true;
            } else {
                hitOnYInvert = false;
            }
            if ((hitOnXInvert && !(hitOnYInvert))) {
                ySpeed = (0 - ySpeed);
            } else {
                if ((hitOnYInvert && !(hitOnXInvert))) {
                    xSpeed = (0 - xSpeed);
                } else {
                    xSpeed = (0 - xSpeed);
                    ySpeed = (0 - ySpeed);
                }
            }
            x = previousX;
            y = previousY;
            x = (x + xSpeed);
            y = (y + ySpeed);
        }
        _reg3 = 0;
    L_00769:
        if ((_reg3 < _root.TANKS)) {
            if ((_root.game[("tank" + _reg3)].currentEquipment == "shield")) {
                _root.game[("tank" + _reg3)].equipment.repulseBullet(this);
            } else {
                if ((_root.game[("tank" + _reg3)].currentEquipment == "elToro")) {
                    _root.game[("tank" + _reg3)].equipment.repulseBullet(this);
                }
            }
            _reg3 = (_reg3 + 1);
            goto L_00769;
        }
        i = (i + 1);
        goto L_00034;
    }
    _x = x;
    _y = y;
    if (((deadly == 0) && ((_root.MASTER == undefined) || _root.MASTER))) {
        var i = 0;
    L_01070:
        if ((i < _root.TANKS)) {
            if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)], {x: 0, y: 0}))) {
                _root.registerHit(owner, _root.game[("tank" + i)]);
                owner.bulletsFired = (owner.bulletsFired - 1);
                _root.destroyTank(i);
                if (_root.MASTER) {
                    _root.sendKillToSlaves("bullet", id, owner.username, i);
                    _root.sendKillToServer("bullet", owner.username, _root.game[("tank" + i)].username);
                }
                this.removeMovieClip();
            }
            i = (i + 1);
            goto L_01070;
        }
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    lifetime = (lifetime - 1);
    if ((lifetime <= 0)) {
        owner.bulletsFired = (owner.bulletsFired - 1);
        if (_root.soundOn) {
            _root.soundPoof.start();
        }
        _reg3 = 0;
    L_01556:
        if ((_reg3 < (_root.NUMBEROFSMOKECLOUDS * 2))) {
            s = _root.game.createEmptyMovieClip(("smokebullet" + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
            s.lineStyle((5 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (10 + random(20)));
            s.moveTo(0, 0);
            s.lineTo(0, 1);
            s.xspeed = ((xSpeed * _root.BULLETHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
            s.yspeed = ((ySpeed * _root.BULLETHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
            s.x = _x;
            s.y = _y;
            s._x = s.x;
            s._y = s.y;
            s.hitCheck = function(mc, point) {
                this.localToGlobal(point);
                if (mc.hitTest(point.x, point.y, true)) {
                    return true;
                }
                return false;
            };
            s.onEnterFrame = function() {
                if (_root.frozen) {
                    return;
                }
                this._xscale = (this._xscale + 2);
                this._yscale = (this._yscale + 2);
                this._alpha = (this._alpha - (15 - (Math.random() * 2)));
                this.xspeed = (this.xspeed * 0.93);
                this.yspeed = (this.yspeed * 0.93);
                this.x = (this.x + this.xspeed);
                this.y = (this.y + this.yspeed);
                this._x = this.x;
                this._y = this.y;
                if (this.hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                    this.xspeed = (this.xspeed * 0.25);
                    this.yspeed = (this.yspeed * 0.25);
                }
                if ((this._alpha <= 0)) {
                    this.removeMovieClip();
                }
            };
            _reg3 = (_reg3 + 1);
            goto L_01556;
        }
        this.removeMovieClip();
    }
};
