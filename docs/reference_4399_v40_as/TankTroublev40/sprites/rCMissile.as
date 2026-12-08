// Source: 4399_TankTroublev40.swf | DefineSprite 'rCMissile' (cid=237, frames=1)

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
    if (owner.alive) {
        if (owner.mouseTank) {
            _reg6 = (_root.game.mazemc._xmouse - _x);
            _reg7 = (_root.game.mazemc._ymouse - _y);
            _reg8 = Math.sqrt((Math.pow(_reg6, 2) + Math.pow(_reg7, 2)));
            if ((_reg6 < 0)) {
                if ((_reg7 < 0)) {
                    aimAngle = (-3.141593 + Math.atan((_reg7 / _reg6)));
                } else {
                    aimAngle = (3.141593 + Math.atan((_reg7 / _reg6)));
                }
            } else {
                if ((_reg6 > 0)) {
                    aimAngle = Math.atan((_reg7 / _reg6));
                } else {
                    if ((_reg7 < 0)) {
                        aimAngle = -1.570796;
                    } else {
                        aimAngle = 1.570796;
                    }
                }
            }
            _rotation = (((aimAngle + 1.570796) * 180) / 3.141593);
        } else {
            if (Key.isDown(owner.KEYTURNLEFT)) {
                turnLeft = true;
            } else {
                turnLeft = false;
            }
            if (Key.isDown(owner.KEYTURNRIGHT)) {
                turnRight = true;
            } else {
                turnRight = false;
            }
            turnSize = 0;
            if (turnLeft) {
                turnSize = (0 - turnSpeed);
            }
            if (turnRight) {
                turnSize = (turnSize + turnSpeed);
            }
            _rotation = (_rotation + turnSize);
        }
    }
    xSpeed = (xSpeed + ((((0.35 * Math.cos((((_rotation - 90) * 3.141593) / 180))) * _root.REMOTESPEED) / _root.REMOTEHITCHECKINTERVALS) * (_root.SCALE / 50)));
    ySpeed = (ySpeed + ((((0.35 * Math.sin((((_rotation - 90) * 3.141593) / 180))) * _root.REMOTESPEED) / _root.REMOTEHITCHECKINTERVALS) * (_root.SCALE / 50)));
    _reg3 = Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed)));
    if ((_reg3 > ((_root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS) * (_root.SCALE / 50)))) {
        xSpeed = (xSpeed * (((_root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS) / _reg3) * (_root.SCALE / 50)));
        ySpeed = (ySpeed * (((_root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS) / _reg3) * (_root.SCALE / 50)));
    }
    i = 0;
L_01148:
    if ((i < _root.REMOTEHITCHECKINTERVALS)) {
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
                _rotation = (180 - _rotation);
            } else {
                if ((hitOnYInvert && !(hitOnXInvert))) {
                    xSpeed = (0 - xSpeed);
                    _rotation = (0 - _rotation);
                } else {
                    xSpeed = (0 - xSpeed);
                    ySpeed = (0 - ySpeed);
                    _rotation = (_rotation + 180);
                }
            }
            x = previousX;
            y = previousY;
            x = (x + xSpeed);
            y = (y + ySpeed);
        }
        i = (i + 1);
        goto L_01148;
    }
    _x = x;
    _y = y;
    var i = 0;
L_02006:
    if ((i < _root.REMOTESMOKECLOUDS)) {
        _reg5 = _root.game.getNextHighestDepth();
        _root.game.createEmptyMovieClip(("remoteSmoke-" + _reg5), _root.game.getNextHighestDepth());
        s = _root.game[("remoteSmoke-" + _reg5)];
        if ((homing && (Math.random() > 0.5))) {
            s.lineStyle((4 * (_root.SCALE / 50)), targetColor, 20);
        } else {
            s.lineStyle((4 * (_root.SCALE / 50)), (Math.round((random(4) + 6)) * 1118481), 20);
        }
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = ((0 - this.xSpeed) + ((Math.random() - 0.5) * (_root.SCALE / 50)));
        s.yspeed = ((0 - this.ySpeed) + ((Math.random() - 0.5) * (_root.SCALE / 50)));
        _reg3 = Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed)));
        if (isNaN(_reg3)) {
            _reg3 = 1;
        }
        s.x = (this._x + ((((-8 * this.xSpeed) / _reg3) + ((5 * Math.random()) - 2.5)) * (_root.SCALE / 50)));
        s.y = (this._y + ((((-8 * this.ySpeed) / _reg3) + ((5 * Math.random()) - 2.5)) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (4 - (Math.random() * 4)));
            this.xspeed = (this.xspeed * 0.95);
            this.yspeed = (this.yspeed * 0.95);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        i = (i + 1);
        goto L_02006;
    }
    if ((deadly == 0)) {
        var i = 0;
    L_03231:
        if ((i < _root.TANKS)) {
            if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)], {x: 0, y: 0}))) {
                _root.registerHit(owner, _root.game[("tank" + i)]);
                owner.remoteControlling = false;
                _root.setWeapon(owner, "bullet");
                _root.destroyTank(i);
                this.removeMovieClip();
            }
            i = (i + 1);
            goto L_03231;
        }
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    lifetime = (lifetime - 1);
    if ((lifetime <= 0)) {
        owner.remoteControlling = false;
        _root.setWeapon(owner, "bullet");
        if (_root.soundOn) {
            _root.soundPoof.start();
        }
        _reg4 = 0;
    L_03639:
        if ((_reg4 < (_root.NUMBEROFSMOKECLOUDS * 2))) {
            s = _root.game.createEmptyMovieClip(("smokeremotebullet" + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
            s.lineStyle((5 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (10 + random(20)));
            s.moveTo(0, 0);
            s.lineTo(0, 1);
            s.xspeed = ((xSpeed * _root.REMOTEHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
            s.yspeed = ((ySpeed * _root.REMOTEHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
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
            _reg4 = (_reg4 + 1);
            goto L_03639;
        }
        this.removeMovieClip();
    }
};
