// Source: 4399_TankTroublev40.swf | DefineSprite 'homingbullet' (cid=225, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
stop();
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (homing) {
        _reg12 = Math.floor((x / _root.SCALE));
        _reg11 = Math.floor((y / _root.SCALE));
        _reg10 = 1000;
        _reg13 = undefined;
        _reg14 = undefined;
        _reg4 = 0;
    L_00153:
        if ((_reg4 < _root.TANKS)) {
            _reg6 = Math.floor((_root.game[("tank" + _reg4)].x / _root.SCALE));
            _reg8 = Math.floor((_root.game[("tank" + _reg4)].y / _root.SCALE));
            if (!(_root.game[("tank" + _reg4)].alive)) {
            } else {
                _reg5 = _root.distancesForMaze[_reg12][_reg11][_reg6][_reg8];
                if (((_reg5 < _reg10) || ((_reg5 == _reg10) && (_root.game[("tank" + _reg4)] != owner)))) {
                    _reg10 = _reg5;
                    _reg13 = _reg6;
                    _reg14 = _reg8;
                    target = _root.game[("tank" + _reg4)];
                    targetColor = target.baseColor;
                }
            }
            _reg4 = (_reg4 + 1);
            goto L_00153;
        }
        if (!(target.alive)) {
            homing = false;
        } else {
            if ((target != oldTarget)) {
                if (_root.soundOn) {
                    _root.soundHoming.start();
                }
            }
            oldTarget = target;
            _reg17 = _root.getShortestPathWithDistances(_root.maze, _root.distancesForMaze[_reg12][_reg11], _reg12, _reg11, _reg13, _reg14);
            _reg15 = undefined;
            _reg16 = undefined;
            if (((_root.distancesForMaze[_reg12][_reg11][_reg13][_reg14] + 1) <= 1)) {
                _reg15 = target.x;
                _reg16 = target.y;
            } else {
                _reg15 = ((_reg17[0].x + 0.5) * _root.SCALE);
                _reg16 = ((_reg17[0].y + 0.5) * _root.SCALE);
            }
            soundCounter = (soundCounter + 1);
            if (_root.soundOn) {
                if ((soundCounter > ((_root.distancesForMaze[_reg12][_reg11][_reg13][_reg14] + 1) * 4))) {
                    soundCounter = 0;
                    _root.soundHoming2.start();
                }
            }
            _reg4 = 0;
        L_00999:
            if ((_reg4 < _root.HOMINGHITCHECKINTERVALS)) {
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
                if (((_reg15 - x) < 0)) {
                    xSpeed = (xSpeed - (0.12 / _root.HOMINGHITCHECKINTERVALS));
                } else {
                    xSpeed = (xSpeed + (0.12 / _root.HOMINGHITCHECKINTERVALS));
                }
                if (((_reg16 - y) < 0)) {
                    ySpeed = (ySpeed - (0.12 / _root.HOMINGHITCHECKINTERVALS));
                } else {
                    ySpeed = (ySpeed + (0.12 / _root.HOMINGHITCHECKINTERVALS));
                }
                _reg3 = Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed)));
                if ((_reg3 > ((_root.HOMINGSPEED / _root.HOMINGHITCHECKINTERVALS) * (_root.SCALE / 50)))) {
                    xSpeed = ((((xSpeed / _reg3) * _root.HOMINGSPEED) / _root.HOMINGHITCHECKINTERVALS) * (_root.SCALE / 50));
                    ySpeed = ((((ySpeed / _reg3) * _root.HOMINGSPEED) / _root.HOMINGHITCHECKINTERVALS) * (_root.SCALE / 50));
                }
                _reg4 = (_reg4 + 1);
                goto L_00999;
            }
        }
    } else {
        _reg4 = 0;
    L_02124:
        if ((_reg4 < _root.HOMINGHITCHECKINTERVALS)) {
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
            _reg4 = (_reg4 + 1);
            goto L_02124;
        }
    }
    _x = x;
    _y = y;
    if ((xSpeed < 0)) {
        if ((ySpeed < 0)) {
            aimAngle = (-3.141593 + Math.atan((ySpeed / xSpeed)));
        } else {
            aimAngle = (3.141593 + Math.atan((ySpeed / xSpeed)));
        }
    } else {
        if ((xSpeed > 0)) {
            aimAngle = Math.atan((ySpeed / xSpeed));
        } else {
            if ((ySpeed < 0)) {
                aimAngle = -1.570796;
            } else {
                aimAngle = 1.570796;
            }
        }
    }
    _rotation = (((aimAngle + 1.570796) * 180) / 3.141593);
    _reg4 = 0;
L_03217:
    if ((_reg4 < _root.HOMINGSMOKECLOUDS)) {
        _reg9 = _root.game.getNextHighestDepth();
        _root.game.createEmptyMovieClip(("homingSmoke-" + _reg9), _root.game.getNextHighestDepth());
        s = _root.game[("homingSmoke-" + _reg9)];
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
        _reg4 = (_reg4 + 1);
        goto L_03217;
    }
    if ((deadly == 0)) {
        _reg4 = 0;
    L_04441:
        if ((_reg4 < _root.TANKS)) {
            if ((_root.game[("tank" + _reg4)].alive && hitCheck(_root.game[("tank" + _reg4)], {x: 0, y: 0}))) {
                _root.registerHit(owner, _root.game[("tank" + _reg4)]);
                owner.homingReady = true;
                _root.setWeapon(owner, "bullet");
                _root.destroyTank(_reg4);
                this.removeMovieClip();
            }
            _reg4 = (_reg4 + 1);
            goto L_04441;
        }
    }
    if ((startuptime >= 0)) {
        startuptime = (startuptime - 1);
    }
    if ((startuptime == 0)) {
        homing = true;
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    lifetime = (lifetime - 1);
    if ((lifetime <= 0)) {
        owner.homingReady = true;
        _root.setWeapon(owner, "bullet");
        if (_root.soundOn) {
            _root.soundPoof.start();
        }
        _reg7 = 0;
    L_04908:
        if ((_reg7 < (_root.NUMBEROFSMOKECLOUDS * 2))) {
            s = _root.game.createEmptyMovieClip(("smokebullet" + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
            s.lineStyle((5 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (10 + random(20)));
            s.moveTo(0, 0);
            s.lineTo(0, 1);
            s.xspeed = ((xSpeed * _root.HOMINGHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
            s.yspeed = ((ySpeed * _root.HOMINGHITCHECKINTERVALS) + ((0.5 * ((Math.random() * 8) - 4)) * (_root.SCALE / 50)));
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
            _reg7 = (_reg7 + 1);
            goto L_04908;
        }
        this.removeMovieClip();
    }
};
