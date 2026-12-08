// Source: 4399_TankTroublev40.swf | DefineSprite 'electricbullet' (cid=216, frames=1)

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
        i = (i + 1);
        goto L_00034;
    }
    _x = x;
    _y = y;
    if ((((deadly == 0) && (this == firstBullet)) && (lastBullet instanceof MovieClip))) {
        sparkMC.clear();
        _reg7 = (lastBullet.x - this.x);
        _reg8 = (lastBullet.y - this.y);
        _reg6 = Math.sqrt(((_reg7 * _reg7) + (_reg8 * _reg8)));
        sparkMC.points = new Array();
        _reg9 = ((0 - _reg8) / _reg6);
        _reg10 = (_reg7 / _reg6);
        sparkMC.waveCounter = (sparkMC.waveCounter + 0.5);
        _reg7 = ((_reg7 / _reg6) * 5);
        _reg8 = ((_reg8 / _reg6) * 5);
        _reg5 = 0;
    L_01129:
        if ((_reg5 <= (_reg6 / 5))) {
            _reg3 = ((Math.cos(((_reg5 / 5) + sparkMC.waveCounter)) * Math.min(1, Math.min((_reg5 / 5), (((_reg6 / 5) - _reg5) / 5)))) * 10);
            sparkMC.points[_reg5] = {x: ((this.x + (_reg5 * _reg7)) + (_reg9 * _reg3)), y: ((this.y + (_reg5 * _reg8)) + (_reg10 * _reg3))};
            _reg5 = (_reg5 + 1);
            goto L_01129;
        }
        _reg5 = 0;
    L_01395:
        if ((_reg5 < 2)) {
            sparkMC.moveTo(sparkMC.points[0].x, sparkMC.points[0].y);
            var i = 1;
        L_01503:
            if ((i < (sparkMC.points.length - 1))) {
                sparkMC.lineStyle(((Math.random() * 2) + 1), ((Math.random() >= 0.5) ? 10066431 : 6711039), ((Math.random() * 30) + 70));
                sparkMC.lineTo(((sparkMC.points[i].x + (Math.random() * 10)) - 5), ((sparkMC.points[i].y + (Math.random() * 10)) - 5));
                i = (i + 1);
                goto L_01503;
            }
            if ((sparkMC.points.length >= 2)) {
                sparkMC.lineTo(sparkMC.points[i].x, sparkMC.points[i].y);
            }
            _reg5 = (_reg5 + 1);
            goto L_01395;
        }
        if ((!(sparkMC.shooting) && (Math.random() > 0.85))) {
            sparkMC.shooting = true;
            var i = Math.floor((Math.random() * sparkMC.points.length));
            sparkMC.shootingPoints = new Array();
            sparkMC.shootingPoints[sparkMC.shootingPoints.length] = {x: sparkMC.points[i].x, y: sparkMC.points[i].y};
        }
        if (sparkMC.shooting) {
            sparkMC.moveTo(sparkMC.shootingPoints[0].x, sparkMC.shootingPoints[0].y);
            sparkMC.shootingPoints[sparkMC.shootingPoints.length] = {x: (sparkMC.shootingPoints[(sparkMC.shootingPoints.length - 1)].x + (((Math.random() >= 0.5) ? -1 : 1) * ((Math.random() * 10) + 5))), y: (sparkMC.shootingPoints[(sparkMC.shootingPoints.length - 1)].y + (((Math.random() >= 0.5) ? -1 : 1) * ((Math.random() * 10) + 5)))};
            var i = 0;
        L_02684:
            if ((i < sparkMC.shootingPoints.length)) {
                sparkMC.lineStyle(((sparkMC.shootingPoints.length - i) / 2), ((Math.random() >= 0.5) ? 10066431 : 6711039), 100);
                sparkMC.lineTo(((sparkMC.shootingPoints[i].x + (Math.random() * 5)) - 2.5), ((sparkMC.shootingPoints[i].y + (Math.random() * 5)) - 2.5));
                i = (i + 1);
                goto L_02684;
            }
            if ((sparkMC.shootingPoints.length == 6)) {
                sparkMC.shooting = false;
            }
        }
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    lifetime = (lifetime - 1);
    if ((lifetime <= 0)) {
        owner.electricReady = true;
        _root.setWeapon(owner, "bullet");
        if (_root.soundOn) {
            _root.soundPoof.start();
        }
        _reg4 = 0;
    L_03212:
        if ((_reg4 < (_root.NUMBEROFSMOKECLOUDS * 2))) {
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
            _reg4 = (_reg4 + 1);
            goto L_03212;
        }
        sparkMC.removeMovieClip();
        this.removeMovieClip();
    }
};
