// Source: 4399_TankTroublev40.swf | DefineSprite 'mine' (cid=234, frames=2)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
function detonate() {
    _root.shake = Math.min(_root.MAXSHAKE, (_root.shake + 7));
    if (_root.soundOn) {
        _root.soundExplosion3.start();
        _root.soundExplosion3.start();
        _root.soundExplosion3.start();
    }
    _reg4 = 0;
L_00150:
    if ((_reg4 < _root.MINEFRAGMENTS)) {
        fragDepth = _root.game.getNextHighestDepth();
        fragName = ("fragfragment" + fragDepth);
        frag = _root.game.attachMovie("fragbombfragment", fragName, fragDepth);
        frag.x = _x;
        frag.y = _y;
        frag._x = frag.x;
        frag._y = frag.y;
        frag._xscale = (170 * (_root.SCALE / 50));
        frag._yscale = (170 * (_root.SCALE / 50));
        frag._rotation = random(360);
        _reg6 = (25 + random(25));
        frag.rotSpeed = ((Math.random() <= 0.5) ? (0 - _reg6) : _reg6);
        _reg3 = random(360);
        frag.xSpeed = (((Math.cos((((_reg3 - 90) * 3.141593) / 180)) * ((_root.FRAGSPEED - (Math.random() * _root.FRAGSPEED)) + 4)) / _root.FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
        frag.ySpeed = (((Math.sin((((_reg3 - 90) * 3.141593) / 180)) * ((_root.FRAGSPEED - (Math.random() * _root.FRAGSPEED)) + 4)) / _root.FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
        frag.active = true;
        frag.owner = owner;
        _reg4 = (_reg4 + 1);
        goto L_00150;
    }
    _reg5 = 0;
L_00848:
    if ((_reg5 < _root.MINESMOKECLOUDS)) {
        s = _root.game.createEmptyMovieClip(((("smokemine" + owner) + "-") + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
        s.lineStyle((15 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_x + (s.xspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s.y = ((_y + (s.yspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (3 - (Math.random() * 2)));
            this.xspeed = (this.xspeed * 0.93);
            this.yspeed = (this.yspeed * 0.93);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg5 = (_reg5 + 1);
        goto L_00848;
    }
    this.removeMovieClip();
}
stop();
onEnterFrame = function() {
    if (_root.frozen) {
        blinker.stop();
        return;
    }
    i = 0;
L_00056:
    if ((i < _root.MINEHITCHECKINTERVALS)) {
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
        i = (i + 1);
        goto L_00056;
    }
    xSpeed = (xSpeed * 0.75);
    ySpeed = (ySpeed * 0.75);
    _x = x;
    _y = y;
    if (!(landed)) {
        if (((Math.abs(xSpeed) < 0.15) && (Math.abs(ySpeed) < 0.15))) {
            landed = true;
            xSpeed = 0;
            ySpeed = 0;
            if (_root.soundOn) {
                _root.soundMineLand.start();
            }
            _reg4 = 0;
        L_01053:
            if ((_reg4 < (_root.NUMBEROFDUSTCLOUDS / 2))) {
                s = _root.game.mazebg.createEmptyMovieClip(("minedust-" + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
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
                goto L_01053;
            }
        }
    }
    if (((deadly == 0) && !(armed))) {
        var i = 0;
    L_02132:
        if ((i < _root.TANKS)) {
            _reg3 = 0;
        L_02170:
            if ((_reg3 < 6.283185)) {
                if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)].base, {x: (Math.cos(_reg3) * 25), y: (Math.sin(_reg3) * 25)}))) {
                    armed = true;
                    _root.soundMineActivate.stop("soundMineActivate");
                    if (_root.soundOn) {
                        _root.soundMineArm.start();
                    }
                } else {
                    _reg3 = (_reg3 + 0.5);
                    goto L_02170;
                }
            }
            if (armed) {
            } else {
                i = (i + 1);
                goto L_02132;
            }
        }
    }
    if ((armed && !(detonating))) {
        _reg5 = false;
        var i = 0;
    L_02515:
        if ((i < _root.TANKS)) {
            _reg3 = 0;
        L_02553:
            if ((_reg3 < 6.283185)) {
                if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)].base, {x: (Math.cos(_reg3) * 25), y: (Math.sin(_reg3) * 25)}))) {
                    _reg5 = true;
                } else {
                    _reg3 = (_reg3 + 0.5);
                    goto L_02553;
                }
            }
            if (_reg5) {
            } else {
                i = (i + 1);
                goto L_02515;
            }
        }
        if (!(_reg5)) {
            detonating = true;
            if (_root.soundOn) {
                _root.soundMineDetonate.start();
            }
        }
    }
    if (detonating) {
        if ((detonateCounter > 0)) {
            detonateCounter = (detonateCounter - 1);
        }
        if ((detonateCounter == 0)) {
            _root.soundMineDetonate.stop("soundMineDetonateCharge");
            detonate();
        }
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    if ((deadly == 1)) {
        gotoAndStop(2);
        if (_root.soundOn) {
            _root.soundMineActivate.start();
        }
    }
    if (((deadly == 0) && !(armed))) {
        if ((hideCounter > 0)) {
            hideCounter = (hideCounter - 1);
        }
        if ((hideCounter == 0)) {
            if ((_alpha > 0)) {
                _alpha = (_alpha - 10);
            }
        }
    } else {
        if (armed) {
            if ((_alpha < 100)) {
                _alpha = (_alpha + 10);
            }
        }
    }
};
