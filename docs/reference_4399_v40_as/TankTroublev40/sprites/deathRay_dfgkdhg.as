// Source: 4399_TankTroublev40.swf | DefineSprite 'deathRay dfgkdhg' (cid=214, frames=1)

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
var darkerOwnerColor = ownerColor;
var colors = new Array(16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor);
var alphas = new Array(100, 100, 100, 100, 100, 100, 100, 100, 100, 100);
var fractions = new Array(0, 25, 50, 75, 100, 125, 150, 175, 200, 225);
var nextColor = 16777215;
var lengthCounter = 0;
var biggestCircleCenter;
var biggestCircleRadius;
var biggestCircleStartAngle;
var straightLine;
var leftSide;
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
    if ((warmup == 0)) {
        _root.soundDeathRayCharge.stop("soundDeathRayCharge");
        if (_root.soundOn) {
            _root.soundDeathRayFire.start();
        }
        x = 0;
        y = 0;
        _reg21 = new Object({x: 0, y: 0});
        _reg18 = new Object({x: (xSpeed * 400), y: (ySpeed * 400)});
        _reg7 = new Object({x: _reg18.y, y: (0 - _reg18.x)});
        biggestCircleRadius = 0;
        straightLine = true;
        _reg15 = 0;
    L_00517:
        if ((_reg15 < _root.TANKS)) {
            _reg3 = _root.game[("tank" + _reg15)];
            if ((_reg3 == owner)) {
            } else {
                if (_reg3.alive) {
                    _reg9 = new Object({x: (_reg3.x - this._x), y: (_reg3.y - this._y)});
                    if ((((_reg18.x * _reg9.x) + (_reg18.y * _reg9.y)) <= 0)) {
                    } else {
                        straightLine = (Math.abs(((_reg7.x * _reg9.x) + (_reg7.y * _reg9.y))) <= 1e-05);
                        if (straightLine) {
                            goto L_01723;
                        }
                        _reg17 = Math.sqrt(((_reg7.x * _reg7.x) + (_reg7.y * _reg7.y)));
                        _reg7.x = (_reg7.x / _reg17);
                        _reg7.y = (_reg7.y / _reg17);
                        _reg12 = (((_reg9.x * _reg9.x) + (_reg9.y * _reg9.y)) / (((2 * _reg7.x) * _reg9.x) + ((2 * _reg7.y) * _reg9.y)));
                        if ((_reg12 > 0)) {
                            _reg12 = Math.max((650 * (_root.SCALE / 50)), _reg12);
                        } else {
                            _reg12 = Math.min((-650 * (_root.SCALE / 50)), _reg12);
                        }
                        _reg8 = new Object({x: (_reg7.x * _reg12), y: (_reg7.y * _reg12)});
                        _reg16 = Math.sqrt(((_reg8.x * _reg8.x) + (_reg8.y * _reg8.y)));
                        if (((_reg16 > biggestCircleRadius) || ((_reg16 == biggestCircleRadius) && (Math.random() >= 0.5)))) {
                            biggestCircleRadius = _reg16;
                            biggestCircleCenter = _reg8;
                            if (((0 - _reg8.x) != 0)) {
                                if (((0 - _reg8.x) > 0)) {
                                    biggestCircleStartAngle = (1.570796 + Math.atan(((0 - _reg8.y) / (0 - _reg8.x))));
                                } else {
                                    biggestCircleStartAngle = (-1.570796 + Math.atan(((0 - _reg8.y) / (0 - _reg8.x))));
                                }
                            } else {
                                if (((0 - _reg8.y) > 0)) {
                                    biggestCircleStartAngle = 3.141593;
                                } else {
                                    if (((0 - _reg8.y) < 0)) {
                                        biggestCircleStartAngle = 0;
                                    }
                                }
                            }
                            biggestCircleStartAngle = (biggestCircleStartAngle - 1.570796);
                            leftSide = (((_reg7.x * _reg9.x) + (_reg7.y * _reg9.y)) > 0);
                        }
                    }
                }
            }
            _reg15 = (_reg15 + 1);
            goto L_00517;
        }
        _reg14 = false;
    L_01733:
        if (hitCheck(_root.game.mazebg, {x: x, y: y})) {
            if (straightLine) {
                x = (x + xSpeed);
                y = (y + ySpeed);
            } else {
                _reg4 = ((!(leftSide) ? 1 : -1) * Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed))));
                x = (biggestCircleCenter.x + (Math.cos((biggestCircleStartAngle + ((lengthCounter * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
                y = (biggestCircleCenter.y + (Math.sin((biggestCircleStartAngle + ((lengthCounter * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
            }
            lengthCounter = (lengthCounter + 1);
            if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
                if (!(_reg14)) {
                    _reg11 = {x: x, y: y};
                    localToGlobal(_reg11);
                    _root.game.mazebg.globalToLocal(_reg11);
                    collisionPoints.push(_reg11);
                    _reg14 = true;
                }
            } else {
                if (_reg14) {
                    _reg11 = {x: x, y: y};
                    localToGlobal(_reg11);
                    _root.game.mazebg.globalToLocal(_reg11);
                    collisionPoints.push(_reg11);
                }
            }
            _reg14 = false;
            goto L_01733;
        }
        if (straightLine) {
            if ((((!(hitCheck(_root.game.mazebg, {x: (x + (2.5 * (_root.SCALE / 50))), y: y})) || !(hitCheck(_root.game.mazebg, {x: (x - (2.5 * (_root.SCALE / 50))), y: y}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y + (2.5 * (_root.SCALE / 50)))}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y - (2.5 * (_root.SCALE / 50)))})))) {
                x = (x - xSpeed);
                y = (y - ySpeed);
                lengthCounter = (lengthCounter - 1);
                goto L_02367;
            }
        } else {
            if ((((!(hitCheck(_root.game.mazebg, {x: (x + (2.5 * (_root.SCALE / 50))), y: y})) || !(hitCheck(_root.game.mazebg, {x: (x - (2.5 * (_root.SCALE / 50))), y: y}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y + (2.5 * (_root.SCALE / 50)))}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y - (2.5 * (_root.SCALE / 50)))})))) {
                lengthCounter = (lengthCounter - 1);
                x = (biggestCircleCenter.x + (Math.cos((biggestCircleStartAngle + ((lengthCounter * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
                y = (biggestCircleCenter.y + (Math.sin((biggestCircleStartAngle + ((lengthCounter * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
                goto L_02762;
            }
        }
        active = true;
        warmup = (warmup - 1);
    }
    if (active) {
        ballSize = Math.max(0, (ballSize - 5));
        rayThickness = Math.min(5, (rayThickness + 1));
        _reg15 = 0;
    L_03383:
        if ((_reg15 < collisionPoints.length)) {
            _reg10 = 0;
        L_03421:
            if ((_reg10 < 1)) {
                if ((Math.random() > 0.5)) {
                } else {
                    p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                    this.swapDepths(p);
                    particleCounter = (particleCounter + 1);
                    _reg13 = (Math.random() * 360);
                    _reg4 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                    p.x = collisionPoints[_reg15].x;
                    p.y = collisionPoints[_reg15].y;
                    p._x = p.x;
                    p._y = p.y;
                    p.lineStyle(((Math.random() + 1) * (_root.SCALE / 50)), ((Math.random() <= 0.7) ? ownerColor : darkerOwnerColor));
                    p.moveTo(0, 0);
                    _reg5 = 0;
                    _reg6 = 0;
                    _reg10 = 0;
                L_04015:
                    if ((_reg10 < 8)) {
                        _reg5 = (_reg5 + ((Math.random() * 10) - 5));
                        _reg6 = (_reg6 + ((Math.random() * 10) - 5));
                        p.lineTo((_reg5 * (_root.SCALE / 50)), (_reg6 * (_root.SCALE / 50)));
                        _reg10 = (_reg10 + 1);
                        goto L_04015;
                    }
                    p.onEnterFrame = function() {
                        if (_root.frozen) {
                            return;
                        }
                        this.removeMovieClip();
                    };
                }
                _reg10 = (_reg10 + 1);
                goto L_03421;
            }
            _reg15 = (_reg15 + 1);
            goto L_03383;
        }
        _reg15 = 0;
    L_04309:
        if ((_reg15 < collisionPoints.length)) {
            if ((Math.random() > 0.5)) {
            } else {
                p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                this.swapDepths(p);
                particleCounter = (particleCounter + 1);
                _reg13 = (Math.random() * 360);
                _reg4 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                p.x = collisionPoints[_reg15].x;
                p.y = collisionPoints[_reg15].y;
                p._x = p.x;
                p._y = p.y;
                p.lineStyle((((Math.random() * 2) + 1) * (_root.SCALE / 50)), 5066061);
                p.moveTo(0, 0);
                p.lineTo(1, 0);
                p.xspeed = (Math.cos(_reg13) * _reg4);
                p.yspeed = (Math.sin(_reg13) * _reg4);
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
            _reg15 = (_reg15 + 1);
            goto L_04309;
        }
        _reg15 = 0;
    L_05268:
        if ((_reg15 < _root.TANKS)) {
            _reg3 = _root.game[("tank" + _reg15)];
            if ((_reg3 == owner)) {
            } else {
                if (_reg3.alive) {
                    _reg10 = 0;
                L_05358:
                    if ((_reg10 < _reg3.hitPointsFront.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsFront[_reg10].x, y: _reg3.hitPointsFront[_reg10].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg15);
                        } else {
                            _reg10 = (_reg10 + 1);
                            goto L_05358;
                        }
                    }
                    _reg10 = 0;
                L_05545:
                    if ((_reg10 < _reg3.hitPointsLeft.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsLeft[_reg10].x, y: _reg3.hitPointsLeft[_reg10].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg15);
                        } else {
                            _reg10 = (_reg10 + 1);
                            goto L_05545;
                        }
                    }
                    _reg10 = 0;
                L_05732:
                    if ((_reg10 < _reg3.hitPointsRear.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsRear[_reg10].x, y: _reg3.hitPointsRear[_reg10].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg15);
                        } else {
                            _reg10 = (_reg10 + 1);
                            goto L_05732;
                        }
                    }
                }
            }
            _reg15 = (_reg15 + 1);
            goto L_05268;
        }
    }
    if ((!(active) && (warmup < 0))) {
        rayThickness = (rayThickness - 3);
        if ((rayThickness <= 0)) {
            owner.deathRayReady = true;
            owner.turret.gotoAndStop(20);
            this.removeMovieClip();
        }
    }
    if ((fractions[0] <= 0)) {
        fractions.shift();
        fractions.push(250);
        colors.shift();
        colors.push(nextColor);
        if ((nextColor == ownerColor)) {
            nextColor = 16777215;
        } else {
            nextColor = ownerColor;
        }
    }
    _reg15 = 0;
L_06254:
    if ((_reg15 < fractions.length)) {
        fractions[_reg15] = (fractions[_reg15] - 5);
        _reg15 = (_reg15 + 1);
        goto L_06254;
    }
    clear();
    lineStyle((rayThickness * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation + 90) / 180) * 3.141593)});
    moveTo(0, 0);
    if (straightLine) {
        lineTo(x, y);
    } else {
        _reg15 = 0;
    L_06651:
        if ((_reg15 <= lengthCounter)) {
            _reg4 = ((!(leftSide) ? 1 : -1) * Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed))));
            _reg5 = (biggestCircleCenter.x + (Math.cos((biggestCircleStartAngle + ((_reg15 * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
            _reg6 = (biggestCircleCenter.y + (Math.sin((biggestCircleStartAngle + ((_reg15 * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
            lineTo(_reg5, _reg6);
            _reg15 = (_reg15 + 1);
            goto L_06651;
        }
    }
    lineStyle(((0.5 * rayThickness) * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation - 90) / 180) * 3.141593)});
    moveTo(0, 0);
    if (straightLine) {
        lineTo(x, y);
    } else {
        _reg15 = 0;
    L_07233:
        if ((_reg15 <= lengthCounter)) {
            _reg4 = ((!(leftSide) ? 1 : -1) * Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed))));
            _reg5 = (biggestCircleCenter.x + (Math.cos((biggestCircleStartAngle + ((_reg15 * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
            _reg6 = (biggestCircleCenter.y + (Math.sin((biggestCircleStartAngle + ((_reg15 * _reg4) / biggestCircleRadius))) * biggestCircleRadius));
            lineTo(_reg5, _reg6);
            _reg15 = (_reg15 + 1);
            goto L_07233;
        }
    }
    if (active) {
        lifetime = (lifetime - 1);
    }
    if ((lifetime == 0)) {
        active = false;
    }
};
