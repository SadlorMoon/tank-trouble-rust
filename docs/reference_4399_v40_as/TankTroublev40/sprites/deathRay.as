// Source: 4399_TankTroublev40.swf | DefineSprite 'deathRay' (cid=215, frames=1)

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
function targetClosestTank(s, d) {
    circleCounter = 0;
    straightLine = true;
    targetPosition = undefined;
    _reg13 = 1e+33;
    _reg9 = 0;
L_00064:
    if ((_reg9 < _root.TANKS)) {
        _reg8 = _root.game[("tank" + _reg9)];
        if ((_reg8 == owner)) {
        } else {
            if (_reg8.alive) {
                _reg5 = new Object({x: ((_reg8.x - this._x) - s.x), y: ((_reg8.y - this._y) - s.y)});
                _reg4 = new Object({x: d.y, y: (0 - d.x)});
                if ((((d.x * _reg5.x) + (d.y * _reg5.y)) <= 0)) {
                } else {
                    _reg11 = ((_reg5.x * _reg5.x) + (_reg5.y * _reg5.y));
                    if ((_reg11 > _reg13)) {
                    } else {
                        _reg13 = _reg11;
                        targetPosition = {x: (_reg8.x - this._x), y: (_reg8.y - this._y)};
                        straightLine = (Math.abs(((_reg4.x * _reg5.x) + (_reg4.y * _reg5.y))) <= 1e-05);
                        if (straightLine) {
                        } else {
                            _reg12 = Math.sqrt(((_reg4.x * _reg4.x) + (_reg4.y * _reg4.y)));
                            _reg4.x = (_reg4.x / _reg12);
                            _reg4.y = (_reg4.y / _reg12);
                            _reg7 = (((_reg5.x * _reg5.x) + (_reg5.y * _reg5.y)) / (((2 * _reg4.x) * _reg5.x) + ((2 * _reg4.y) * _reg5.y)));
                            if ((_reg7 > 0)) {
                                _reg7 = Math.max((650 * (_root.SCALE / 50)), _reg7);
                                leftSide = true;
                            } else {
                                _reg7 = Math.min((-650 * (_root.SCALE / 50)), _reg7);
                                leftSide = false;
                            }
                            _reg6 = new Object({x: (s.x + (_reg4.x * _reg7)), y: (s.y + (_reg4.y * _reg7))});
                            targetCircleRadius = Math.sqrt((((_reg6.x - s.x) * (_reg6.x - s.x)) + ((_reg6.y - s.y) * (_reg6.y - s.y))));
                            targetCircleCenter = _reg6;
                            if (((0 - (_reg6.x - s.x)) != 0)) {
                                if (((0 - (_reg6.x - s.x)) > 0)) {
                                    targetCircleStartAngle = (1.570796 + Math.atan(((0 - (_reg6.y - s.y)) / (0 - (_reg6.x - s.x)))));
                                } else {
                                    targetCircleStartAngle = (-1.570796 + Math.atan(((0 - (_reg6.y - s.y)) / (0 - (_reg6.x - s.x)))));
                                }
                            } else {
                                if (((0 - (_reg6.y - s.y)) > 0)) {
                                    targetCircleStartAngle = 3.141593;
                                } else {
                                    if (((0 - (_reg6.y - s.y)) < 0)) {
                                        targetCircleStartAngle = 0;
                                    }
                                }
                            }
                            targetCircleStartAngle = (targetCircleStartAngle - 1.570796);
                        }
                    }
                }
            }
        }
        _reg9 = (_reg9 + 1);
        goto L_00064;
    }
}
trace("-----");
var collisionPoints = new Array();
var rayThickness = 0;
var ballSize = 0;
var particleCounter = 0;
var ownerColor = owner.turretColor;
var darkerOwnerColor = ownerColor;
var colors = new Array(16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor, 16777215, ownerColor);
var alphas = new Array(100, 100, 100, 100, 100, 100, 100, 100, 100, 100);
var fractions = new Array(0, 25, 50, 75, 100, 125, 150, 175, 200, 225);
var nextColor = 16777215;
var lengthCounter = 0;
var curvePoints = new Array();
var circleCounter = 0;
var targetCircleCenter;
var targetCircleRadius;
var targetCircleStartAngle;
var targetPosition;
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
        _reg14 = new Object({x: x, y: y});
        _reg15 = new Object({x: xSpeed, y: ySpeed});
        targetClosestTank(_reg14, _reg15);
        _reg11 = false;
    L_00424:
        if (hitCheck(_root.game.mazebg, {x: x, y: y})) {
            _reg13 = new Object({x: (targetPosition.x - x), y: (targetPosition.y - y)});
            _reg4 = new Object();
            if (straightLine) {
                _reg4.x = xSpeed;
                _reg4.y = ySpeed;
            } else {
                _reg8 = Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed)));
                _reg4.x = (Math.sin((targetCircleStartAngle + (((circleCounter * (!(leftSide) ? 1 : -1)) * _reg8) / targetCircleRadius))) * _reg8);
                _reg4.y = ((0 - Math.cos((targetCircleStartAngle + (((circleCounter * (!(leftSide) ? 1 : -1)) * _reg8) / targetCircleRadius)))) * _reg8);
                if (!(leftSide)) {
                    _reg4.x = (0 - _reg4.x);
                    _reg4.y = (0 - _reg4.y);
                }
            }
            xSpeed = _reg4.x;
            ySpeed = _reg4.y;
            x = (x + xSpeed);
            y = (y + ySpeed);
            lengthCounter = (lengthCounter + 1);
            circleCounter = (circleCounter + 1);
            curvePoints.push({x: x, y: y});
            if (((targetPosition != undefined) && (((_reg4.x * _reg13.x) + (_reg4.y * _reg13.y)) <= 0))) {
                targetClosestTank({x: x, y: y}, _reg4);
            }
            if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
                if (!(_reg11)) {
                    _reg9 = {x: x, y: y};
                    localToGlobal(_reg9);
                    _root.game.mazebg.globalToLocal(_reg9);
                    collisionPoints.push(_reg9);
                    _reg11 = true;
                }
            } else {
                if (_reg11) {
                    _reg9 = {x: x, y: y};
                    localToGlobal(_reg9);
                    _root.game.mazebg.globalToLocal(_reg9);
                    collisionPoints.push(_reg9);
                }
            }
            _reg11 = false;
            goto L_00424;
        }
        x = curvePoints[(curvePoints.length - 1)].x;
        y = curvePoints[(curvePoints.length - 1)].y;
    L_01496:
        if ((((!(hitCheck(_root.game.mazebg, {x: (x + (3 * (_root.SCALE / 50))), y: y})) || !(hitCheck(_root.game.mazebg, {x: (x - (3 * (_root.SCALE / 50))), y: y}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y + (3 * (_root.SCALE / 50)))}))) || !(hitCheck(_root.game.mazebg, {x: x, y: (y - (3 * (_root.SCALE / 50)))})))) {
            curvePoints.pop();
            x = curvePoints[(curvePoints.length - 1)].x;
            y = curvePoints[(curvePoints.length - 1)].y;
            lengthCounter = (lengthCounter - 1);
            goto L_01496;
        }
        active = true;
        warmup = (warmup - 1);
    }
    if (active) {
        ballSize = Math.max(0, (ballSize - 5));
        rayThickness = Math.min(5, (rayThickness + 1));
        _reg12 = 0;
    L_02065:
        if ((_reg12 < collisionPoints.length)) {
            _reg7 = 0;
        L_02103:
            if ((_reg7 < 1)) {
                if ((Math.random() > 0.5)) {
                } else {
                    p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                    this.swapDepths(p);
                    particleCounter = (particleCounter + 1);
                    _reg10 = (Math.random() * 360);
                    _reg8 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                    p.x = collisionPoints[_reg12].x;
                    p.y = collisionPoints[_reg12].y;
                    p._x = p.x;
                    p._y = p.y;
                    p.lineStyle(((Math.random() + 1) * (_root.SCALE / 50)), ((Math.random() <= 0.7) ? ownerColor : darkerOwnerColor));
                    p.moveTo(0, 0);
                    _reg5 = 0;
                    _reg6 = 0;
                    _reg7 = 0;
                L_02697:
                    if ((_reg7 < 8)) {
                        _reg5 = (_reg5 + ((Math.random() * 10) - 5));
                        _reg6 = (_reg6 + ((Math.random() * 10) - 5));
                        p.lineTo((_reg5 * (_root.SCALE / 50)), (_reg6 * (_root.SCALE / 50)));
                        _reg7 = (_reg7 + 1);
                        goto L_02697;
                    }
                    p.onEnterFrame = function() {
                        if (_root.frozen) {
                            return;
                        }
                        this.removeMovieClip();
                    };
                }
                _reg7 = (_reg7 + 1);
                goto L_02103;
            }
            _reg12 = (_reg12 + 1);
            goto L_02065;
        }
        _reg12 = 0;
    L_02991:
        if ((_reg12 < collisionPoints.length)) {
            if ((Math.random() > 0.5)) {
            } else {
                p = _root.game.mazebg.createEmptyMovieClip(((("particle" + particleCounter) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
                this.swapDepths(p);
                particleCounter = (particleCounter + 1);
                _reg10 = (Math.random() * 360);
                _reg8 = ((0.5 + (2 * Math.random())) * (_root.SCALE / 50));
                p.x = collisionPoints[_reg12].x;
                p.y = collisionPoints[_reg12].y;
                p._x = p.x;
                p._y = p.y;
                p.lineStyle((((Math.random() * 2) + 1) * (_root.SCALE / 50)), 5066061);
                p.moveTo(0, 0);
                p.lineTo(1, 0);
                p.xspeed = (Math.cos(_reg10) * _reg8);
                p.yspeed = (Math.sin(_reg10) * _reg8);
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
            _reg12 = (_reg12 + 1);
            goto L_02991;
        }
        _reg12 = 0;
    L_03950:
        if ((_reg12 < _root.TANKS)) {
            _reg3 = _root.game[("tank" + _reg12)];
            if ((_reg3 == owner)) {
            } else {
                if (_reg3.alive) {
                    _reg7 = 0;
                L_04040:
                    if ((_reg7 < _reg3.hitPointsFront.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsFront[_reg7].x, y: _reg3.hitPointsFront[_reg7].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg12);
                        } else {
                            _reg7 = (_reg7 + 1);
                            goto L_04040;
                        }
                    }
                    _reg7 = 0;
                L_04227:
                    if ((_reg7 < _reg3.hitPointsLeft.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsLeft[_reg7].x, y: _reg3.hitPointsLeft[_reg7].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg12);
                        } else {
                            _reg7 = (_reg7 + 1);
                            goto L_04227;
                        }
                    }
                    _reg7 = 0;
                L_04414:
                    if ((_reg7 < _reg3.hitPointsRear.length)) {
                        if ((_reg3.alive && hitCheck2(_reg3, {x: _reg3.hitPointsRear[_reg7].x, y: _reg3.hitPointsRear[_reg7].y}))) {
                            _root.registerHit(owner, _reg3);
                            _root.destroyTank(_reg12);
                        } else {
                            _reg7 = (_reg7 + 1);
                            goto L_04414;
                        }
                    }
                }
            }
            _reg12 = (_reg12 + 1);
            goto L_03950;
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
        if ((nextColor == ownerColor)) {
            nextColor = 16777215;
        } else {
            nextColor = ownerColor;
        }
    }
    _reg12 = 0;
L_04929:
    if ((_reg12 < fractions.length)) {
        fractions[_reg12] = (fractions[_reg12] - 5);
        _reg12 = (_reg12 + 1);
        goto L_04929;
    }
    clear();
    lineStyle((rayThickness * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation + 90) / 180) * 3.141593)});
    moveTo(0, 0);
    _reg12 = 0;
L_05285:
    if ((_reg12 < curvePoints.length)) {
        lineTo(curvePoints[_reg12].x, curvePoints[_reg12].y);
        _reg12 = (_reg12 + 1);
        goto L_05285;
    }
    lineStyle(((0.5 * rayThickness) * (_root.SCALE / 50)));
    lineGradientStyle("linear", colors, alphas, fractions, {matrixType: "box", x: (-750 * (_root.SCALE / 50)), y: (-750 * (_root.SCALE / 50)), w: (1500 * (_root.SCALE / 50)), h: (1500 * (_root.SCALE / 50)), r: (((owner._rotation - 90) / 180) * 3.141593)});
    moveTo(0, 0);
    _reg12 = 0;
L_05653:
    if ((_reg12 < curvePoints.length)) {
        lineTo(curvePoints[_reg12].x, curvePoints[_reg12].y);
        _reg12 = (_reg12 + 1);
        goto L_05653;
    }
    if (active) {
        lifetime = (lifetime - 1);
    }
    if ((lifetime == 0)) {
        active = false;
    }
};
