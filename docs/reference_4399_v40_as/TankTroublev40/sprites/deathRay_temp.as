// Source: 4399_TankTroublev40.swf | DefineSprite 'deathRay temp' (cid=213, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
function hitCheck2(mc, point) {
    mc.localToGlobal(point);
    if (this.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
var collisionPoints = new Array();
var rayThickness = 0;
var ballSize = 0;
var particleCounter = 0;
var ownerColor = ((((16711680 * owner.turretColor.r) / 255) + ((65280 * owner.turretColor.g) / 255)) + ((255 * owner.turretColor.b) / 255));
var darkerOwnerColor = ((((10027008 * owner.turretColor.r) / 255) + ((39168 * owner.turretColor.g) / 255)) + ((153 * owner.turretColor.b) / 255));
var colors = new Array(0, ownerColor, 0, ownerColor, 0, ownerColor, 0, ownerColor, 0, ownerColor);
var alphas = new Array(100, 100, 100, 100, 100, 100, 100, 100, 100, 100);
var fractions = new Array(0, 25, 50, 75, 100, 125, 150, 175, 200, 225);
var nextColor = 0;
var lengthCounter = 0;
onEnterFrame = function() {
    if (_root.frozen) {
        _root.soundDeathRayCharge.stop("soundDeathRayCharge");
        _root.soundDeathRayFire.stop("soundDeathRayFire");
        return;
    }
    if (!(owner.alive)) {
        _root.soundDeathRayCharge.stop("soundDeathRayCharge");
        _root.soundDeathRayFire.stop("soundDeathRayFire");
        this.removeMovieClip();
    }
    if ((warmup > 0)) {
        ballSize = (ballSize + 0.75);
        warmup = (warmup - 1);
    }
    if ((warmup <= 4)) goto L_00222;
    if ((warmup == 0)) {
        _root.soundDeathRayCharge.stop("soundDeathRayCharge");
        if (_root.soundOn) {
            _root.soundDeathRayFire.start();
        }
        x = 0;
        y = 0;
        _reg10 = false;
    L_00347:
        if (hitCheck(_root.game.mazebg, {x: x, y: y})) {
            x = (x + xSpeed);
            y = (y + ySpeed);
            lengthCounter = (lengthCounter + 1);
            if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
                if (!(_reg10)) {
                    _reg7 = {x: x, y: y};
                    localToGlobal(_reg7);
                    _root.game.mazebg.globalToLocal(_reg7);
                    collisionPoints.push(_reg7);
                    _reg10 = true;
                }
            } else {
                if (_reg10) {
                    _reg7 = {x: x, y: y};
                    localToGlobal(_reg7);
                    _root.game.mazebg.globalToLocal(_reg7);
                    collisionPoints.push(_reg7);
                }
            }
            _reg10 = false;
            goto L_00347;
        }
    L_00738:
        if ((((!(hitCheck(_root.game.mazebg, {x: (x + (2.5 * (_root.SCALE / 50))), y: y})) || !(hitCheck(_root.game.mazebg, {x: (x - (2.5 * (_root.SCALE / 50))), y: y}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y + (2.5 * (_root.SCALE / 50)))}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y - (2.5 * (_root.SCALE / 50)))})))) {
            x = (x - xSpeed);
            y = (y - ySpeed);
            lengthCounter = (lengthCounter - 1);
            goto L_00738;
        }
        active = true;
        warmup = (warmup - 1);
    }
    if (active) {
        ballSize = Math.max(0, (ballSize - 5));
        rayThickness = Math.min(5, (rayThickness + 1));
        _reg11 = 0;
    L_01259:
        if ((_reg11 < collisionPoints.length)) {
            _reg6 = 0;
        L_01297:
            if ((_reg6 < 1)) {
                if ((Math.random() > 0.5)) {
                } else {
                    p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                    this.swapDepths(p);
                    particleCounter = (particleCounter + 1);
                    _reg8 = (Math.random() * 360);
                    _reg9 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                    p.x = collisionPoints[_reg11].x;
                    p.y = collisionPoints[_reg11].y;
                    p._x = p.x;
                    p._y = p.y;
                    p.lineStyle(((Math.random() + 1) * (_root.SCALE / 50)), ((Math.random() <= 0.7) ? ownerColor : darkerOwnerColor));
                    p.moveTo(0, 0);
                    _reg4 = 0;
                    _reg5 = 0;
                    _reg6 = 0;
                L_01891:
                    if ((_reg6 < 8)) {
                        _reg4 = (_reg4 + ((Math.random() * 10) - 5));
                        _reg5 = (_reg5 + ((Math.random() * 10) - 5));
                        p.lineTo((_reg4 * (_root.SCALE / 50)), (_reg5 * (_root.SCALE / 50)));
                        _reg6 = (_reg6 + 1);
                        goto L_01891;
                    }
                    p.onEnterFrame = function() {
                        if (_root.frozen) {
                            return;
                        }
                        this.removeMovieClip();
                    };
                }
                _reg6 = (_reg6 + 1);
                goto L_01297;
            }
            _reg11 = (_reg11 + 1);
            goto L_01259;
        }
        _reg11 = 0;
    L_02185:
        if ((_reg11 < collisionPoints.length)) {
            if ((Math.random() > 0.5)) {
            } else {
                p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                this.swapDepths(p);
                particleCounter = (particleCounter + 1);
                _reg8 = (Math.random() * 360);
                _reg9 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                p.x = collisionPoints[_reg11].x;
                p.y = collisionPoints[_reg11].y;
                p._x = p.x;
                p._y = p.y;
                p.lineStyle((((Math.random() * 2) + 1) * (_root.SCALE / 50)), 5066061);
                p.moveTo(0, 0);
                p.lineTo(1, 0);
                p.xspeed = (Math.cos(_reg8) * _reg9);
                p.yspeed = (Math.sin(_reg8) * _reg9);
                p.lifetime = 12;
                p.alpha = 100;
                p.onEnterFrame = function() {
                    if (_root.frozen) {
                        return;
                    }
                    this.x = (this.x + this.xspeed);
                    this.y = (this.y + this.yspeed);
                    this._x = this.x;
                    this._y = this.y;
                    this._alpha = this.alpha;
                    this.xspeed = (this.xspeed * 0.95);
                    this.yspeed = (this.yspeed * 0.95);
                    this.lifetime = (this.lifetime - 1);
                    if ((this.lifetime <= 0)) {
                        this.alpha = (this.alpha - 25);
                    }
                    if ((this.alpha <= 0)) {
                        this.removeMovieClip();
                    }
                };
            }
            _reg11 = (_reg11 + 1);
            goto L_02185;
        }
        _reg11 = 0;
    L_03144:
        if ((_reg11 < _root.TANKS)) {
            _reg3 = _root.game[("tank" + _reg11)];
            if ((_reg3 == owner)) {
            } else {
                if (_reg3.alive) {
                    _reg6 = 0;
                L_03234:
                    if ((_reg6 < _reg3.hitPointsFront.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsFront[_reg6].x, y: _reg3.hitPointsFront[_reg6].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg11);
                        } else {
                            _reg6 = (_reg6 + 1);
                            goto L_03234;
                        }
                    }
                    _reg6 = 0;
                L_03421:
                    if ((_reg6 < _reg3.hitPointsLeft.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsLeft[_reg6].x, y: _reg3.hitPointsLeft[_reg6].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg11);
                        } else {
                            _reg6 = (_reg6 + 1);
                            goto L_03421;
                        }
                    }
                    _reg6 = 0;
                L_03608:
                    if ((_reg6 < _reg3.hitPointsRear.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsRear[_reg6].x, y: _reg3.hitPointsRear[_reg6].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg11);
                        } else {
                            _reg6 = (_reg6 + 1);
                            goto L_03608;
                        }
                    }
                }
            }
            _reg11 = (_reg11 + 1);
            goto L_03144;
        }
    }
    if ((!(active) && (warmup < 0))) {
        rayThickness = (rayThickness - 3);
        if ((rayThickness <= 0)) {
            owner.deathRayReady = true;
            _root.setWeapon(owner, "bullet");
            this.removeMovieClip();
        }
    }
    if ((fractions[0] <= 0)) {
        fractions.shift();
        fractions.push(250);
        colors.shift();
        colors.push(nextColor);
        nextColor = (ownerColor - nextColor);
    }
    _reg11 = 0;
L_04095:
    if ((_reg11 < fractions.length)) {
        fractions[_reg11] = (fractions[_reg11] - 5);
        _reg11 = (_reg11 + 1);
        goto L_04095;
    }
    clear();
    lineStyle((rayThickness * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation + 90) / 180) * 3.141593)});
    moveTo(0, 0);
    lineTo(x, y);
    lineStyle(((0.5 * rayThickness) * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation - 90) / 180) * 3.141593)});
    moveTo(0, 0);
    lineTo(x, y);
    if (active) {
        lifetime = (lifetime - 1);
    }
    if ((lifetime == 0)) {
        active = false;
    }
};
