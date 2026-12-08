// Source: 4399_Assets_GameTank.swf | DefineSprite 'gameTank' (cid=69, frames=1)

// --- Frame 1 ---
function drawHitPoints(points, scale) {
    i = 0;
L_00015:
    if ((i < points.length)) {
        this.lineStyle(10, 65280);
        this.moveTo((points[i].x * scale), (points[i].y * scale));
        this.lineTo(((points[i].x * scale) + 1), (points[i].y * scale));
        i = (i + 1);
        goto L_00015;
    }
}
function hitCheck(points) {
    i = 0;
L_00015:
    if ((i < points.length)) {
        _reg2 = {x: points[i].x, y: points[i].y};
        localToGlobal(_reg2);
        if (_root.game.mazemc.hitTest(_reg2.x, _reg2.y, true)) {
            return true;
        }
        i = (i + 1);
        goto L_00015;
    }
    return false;
}
function expandedHitCheck(points, scale) {
    i = 0;
L_00015:
    if ((i < points.length)) {
        _reg2 = {x: (points[i].x * scale), y: (points[i].y * scale)};
        localToGlobal(_reg2);
        if (_root.game.mazemc.hitTest(_reg2.x, _reg2.y, true)) {
            return true;
        }
        i = (i + 1);
        goto L_00015;
    }
    return false;
}
function attemptToMove(forward, backup, turnLeft, turnRight) {
    STEPS = 5;
    movesSuc = 0;
    turnsSuc = 0;
    moveSize = 0;
    turnSize = 0;
    if (forward) {
        moveSize = (forwardSpeed / STEPS);
    }
    if (backup) {
        moveSize = (moveSize - (backUpSpeed / STEPS));
    }
    if (turnLeft) {
        turnSize = ((0 - turnSpeed) / STEPS);
    }
    if (turnRight) {
        turnSize = (turnSize + (turnSpeed / STEPS));
    }
    hitSomething = false;
    _reg2 = 0;
L_00228:
    if ((_reg2 < STEPS)) {
        _rotation = (_rotation + turnSize);
        x = (x + (Math.cos((((_rotation - 90) * 3.141592653589793) / 180)) * moveSize));
        y = (y + (Math.sin((((_rotation - 90) * 3.141592653589793) / 180)) * moveSize));
        _reg2 = (_reg2 + 1);
        goto L_00228;
    }
    _x = x;
    _y = y;
    if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
        x = oldX;
        y = oldY;
        _x = oldX;
        _y = oldY;
        if ((!(mouseTank) || _root.settingsUseNewMouseControl)) {
            _rotation = oldRot;
        }
        _reg2 = 0;
    L_00673:
        if ((_reg2 < STEPS)) {
            if ((!(mouseTank) || _root.settingsUseNewMouseControl)) {
                oldRot = _rotation;
                _rotation = (_rotation + turnSize);
                if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                    _rotation = oldRot;
                    hitSomething = true;
                }
            } else {
                if ((mouseTank && !(_root.settingsUseNewMouseControl))) {
                    if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                        if (!(_root.settingsUseSmoothCollision)) {
                            _rotation = oldRot;
                        }
                        hitSomething = true;
                    }
                }
            }
            oldX = x;
            oldY = y;
            x = (x + (Math.cos((((_rotation - 90) * 3.141592653589793) / 180)) * moveSize));
            y = (y + (Math.sin((((_rotation - 90) * 3.141592653589793) / 180)) * moveSize));
            _x = x;
            _y = y;
            if (((moveSize > 0) && hitCheck(hitPointsFront))) {
                x = oldX;
                y = oldY;
                _x = oldX;
                _y = oldY;
                hitSomething = true;
            } else {
                if (((moveSize < 0) && hitCheck(hitPointsRear))) {
                    x = oldX;
                    y = oldY;
                    _x = oldX;
                    _y = oldY;
                    hitSomething = true;
                }
            }
            _reg2 = (_reg2 + 1);
            goto L_00673;
        }
        if ((_root.settingsUseSmoothCollision && hitSomething)) {
            _reg2 = 0;
        L_01523:
            if ((_reg2 < 2)) {
                if ((mouseTank && !(_root.settingsUseNewMouseControl))) {
                    attemptToClearFrontAndBack();
                } else {
                    if ((_rotation == oldRot)) {
                        attemptToClearLeftAndRight(moveSize);
                        attemptToClearFrontAndBack();
                        if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                            _rotation = oldRot;
                            if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                                x = oldX;
                                y = oldY;
                                _x = oldX;
                                _y = oldY;
                            }
                        }
                    }
                }
                preventGettingStuckOnCorner();
                _reg2 = (_reg2 + 1);
                goto L_01523;
            }
            spawnSmokeSkidMarks(moveSize);
            if ((Math.random() > 0.3)) {
                spawnRubbleSkidMarks(moveSize);
            }
        }
    }
    offset = ((360 + _rotation) % turnSpeed);
    if (((!(hitSomething) && (offset != 0)) && (!(mouseTank) || _root.settingsUseNewMouseControl))) {
        if ((offset < (turnSpeed / 2))) {
            _rotation = (_rotation - offset);
            if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                _rotation = (_rotation + offset);
            }
        } else {
            _rotation = (_rotation + (turnSpeed - offset));
            if ((((hitCheck(hitPointsFront) || hitCheck(hitPointsRear)) || hitCheck(hitPointsLeft)) || hitCheck(hitPointsRight))) {
                _rotation = (_rotation - (turnSpeed - offset));
            }
        }
    }
    return !(hitSomething);
}
function preventGettingStuckOnCorner() {
    if ((hitCheck(hitPointsLeft) && !(expandedHitCheck(hitPointsRight, 1.1)))) {
        x = (x + ((Math.cos(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
        y = (y + ((Math.sin(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
        _x = x;
        _y = y;
    } else {
        if ((hitCheck(hitPointsRight) && !(expandedHitCheck(hitPointsLeft, 1.1)))) {
            x = (x + ((Math.cos((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
            y = (y + ((Math.sin((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
            _x = x;
            _y = y;
        }
    }
}
function attemptToClearLeftAndRight(moveSize) {
    if (expandedHitCheck(hitPointsLeft, 1.4000000000000001)) {
        if ((moveSize == 0)) {
            x = (x + ((Math.cos(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
            y = (y + ((Math.sin(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
            _x = x;
            _y = y;
        }
        _rotation = (_rotation + ((((moveSize < 0) ? -1 : 1) * turnSpeed) / STEPS));
    } else {
        if (expandedHitCheck(hitPointsRight, 1.4000000000000001)) {
            if ((moveSize == 0)) {
                x = (x + ((Math.cos((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                y = (y + ((Math.sin((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                _x = x;
                _y = y;
            }
            _rotation = (_rotation - ((((moveSize < 0) ? -1 : 1) * turnSpeed) / STEPS));
        } else {
            _rotation = (_rotation + ((((Math.random() <= 0.5) ? 0.5 : -0.5) * turnSpeed) / STEPS));
        }
    }
}
function attemptToClearFrontAndBack() {
    _reg1 = expandedHitCheck(hitPointsFront, 1.1);
    _reg2 = expandedHitCheck(hitPointsRear, 1.1);
    if ((_reg1 && !(_reg2))) {
        x = (x + ((Math.cos((((_rotation - 90) * 3.141592653589793) / 180)) * (0 - backUpSpeed)) / STEPS));
        y = (y + ((Math.sin((((_rotation - 90) * 3.141592653589793) / 180)) * (0 - backUpSpeed)) / STEPS));
        _x = x;
        _y = y;
    } else {
        if ((_reg2 && !(_reg1))) {
            x = (x + ((Math.cos((((_rotation - 90) * 3.141592653589793) / 180)) * forwardSpeed) / STEPS));
            y = (y + ((Math.sin((((_rotation - 90) * 3.141592653589793) / 180)) * forwardSpeed) / STEPS));
            _x = x;
            _y = y;
        } else {
            if ((_reg2 && _reg1)) {
                if (expandedHitCheck(hitPointsLeft, 1.4000000000000001)) {
                    x = (x + ((Math.cos(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                    y = (y + ((Math.sin(((_rotation * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                    _x = x;
                    _y = y;
                } else {
                    x = (x + ((Math.cos((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                    y = (y + ((Math.sin((((_rotation - 180) * 3.141592653589793) / 180)) * backUpSpeed) / STEPS));
                    _x = x;
                    _y = y;
                }
            }
        }
    }
}
function spawnRubbleSkidMarks(moveSize) {
    _reg3 = 0;
L_00017:
    if ((_reg3 < 1)) {
        s = _root.game.mazebg.createEmptyMovieClip(((((("skidmarksmoke" + this) + "-") + _reg3) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
        this.swapDepths(s);
        s.lineStyle(((Math.random() * 2) + 1), 5066061, 100);
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        if ((moveSize == 0)) {
            /* expr */ (((Math.random() <= 0.5) ? 0.5 : -0.5) * (_root.SCALE / 50));
        } else {
            /* expr */ (0 - moveSize);
        }
        _reg5 = undefined;
        s.xspeed = (((_reg5 * Math.cos((((_rotation - 90) * 3.141592653589793) / 180))) * 5) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s.yspeed = (((_reg5 * Math.sin((((_rotation - 90) * 3.141592653589793) / 180))) * 5) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s.x = (((_x + (s.xspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50))) - ((s.yspeed * (Math.random() - 0.5)) * 4));
        s.y = (((_y + (s.yspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50))) + ((s.xspeed * (Math.random() - 0.5)) * 4));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            if (((this.xspeed < 0.5) && (this.yspeed < 0.5))) {
                this._alpha = (this._alpha - (15 - (Math.random() * 10)));
            }
            this.xspeed = (this.xspeed * 0.85);
            this.yspeed = (this.yspeed * 0.85);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            _reg3 = {x: this.x, y: this.y};
            _root.game.mazebg.localToGlobal(_reg3);
            if (_root.game.mazemc.hitTest(_reg3.x, _reg3.y, true)) {
                this.xspeed = 0;
                this.yspeed = 0;
            }
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg3 = (_reg3 + 1);
        goto L_00017;
    }
}
function spawnSmokeSkidMarks(moveSize) {
    _reg3 = 0;
L_00017:
    if ((_reg3 < 2)) {
        s = _root.game.mazebg.createEmptyMovieClip(((((("skidmarksmoke" + this) + "-") + _reg3) + "-") + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
        this.swapDepths(s);
        s.lineStyle((10 * (_root.SCALE / 50)), 11184810, (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        if ((moveSize == 0)) {
            /* expr */ (((Math.random() <= 0.5) ? 0.5 : -0.5) * (_root.SCALE / 50));
        } else {
            /* expr */ (0 - moveSize);
        }
        _reg4 = undefined;
        s.xspeed = (((_reg4 * Math.cos((((_rotation - 90) * 3.141592653589793) / 180))) * 3) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s.yspeed = (((_reg4 * Math.sin((((_rotation - 90) * 3.141592653589793) / 180))) * 3) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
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
        _reg3 = (_reg3 + 1);
        goto L_00017;
    }
}
forwardSpeed = (4 * (_root.SCALE / 50));
backUpSpeed = (2.5 * (_root.SCALE / 50));
turnSpeed = 10;
triggerReleased = true;
bulletsFired = 0;
laserReady = true;
fragFired = false;
alive = true;
gatlingReady = true;
homingReady = true;
minesLayed = 0;
deathRayReady = true;
remoteControlling = false;
electricReady = true;
elToroReady = true;
x = _x;
y = _y;
hitPointsFront = new Array();
hitPointsFront[0] = {x: ((0 - base._width) / 2), y: ((0 - base._height) / 2)};
hitPointsFront[1] = {x: ((0 - base._width) / 4), y: ((0 - base._height) / 2)};
hitPointsFront[2] = {x: (base._width / 4), y: ((0 - base._height) / 2)};
hitPointsFront[3] = {x: (base._width / 2), y: ((0 - base._height) / 2)};
hitPointsFront[4] = {x: ((0 - turret._width) / 6), y: (((0 - turret._height) / 16) * 11)};
hitPointsFront[5] = {x: (turret._width / 6), y: (((0 - turret._height) / 16) * 11)};
hitPointsRear = new Array();
hitPointsRear[0] = {x: ((0 - base._width) / 2), y: (base._height / 2)};
hitPointsRear[1] = {x: ((0 - base._width) / 4), y: (base._height / 2)};
hitPointsRear[2] = {x: 0, y: (base._height / 2)};
hitPointsRear[3] = {x: (base._width / 4), y: (base._height / 2)};
hitPointsRear[4] = {x: (base._width / 2), y: (base._height / 2)};
hitPointsRight = new Array();
hitPointsRight[0] = {x: (base._width / 2), y: (((0 - base._height) / 6) * 2)};
hitPointsRight[1] = {x: (base._width / 2), y: ((0 - base._height) / 6)};
hitPointsRight[2] = {x: (base._width / 2), y: 0};
hitPointsRight[3] = {x: (base._width / 2), y: (base._height / 6)};
hitPointsRight[4] = {x: (base._width / 2), y: ((base._height / 6) * 2)};
hitPointsLeft = new Array();
hitPointsLeft[0] = {x: ((0 - base._width) / 2), y: (((0 - base._height) / 6) * 2)};
hitPointsLeft[1] = {x: ((0 - base._width) / 2), y: ((0 - base._height) / 6)};
hitPointsLeft[2] = {x: ((0 - base._width) / 2), y: 0};
hitPointsLeft[3] = {x: ((0 - base._width) / 2), y: (base._height / 6)};
hitPointsLeft[4] = {x: ((0 - base._width) / 2), y: ((base._height / 6) * 2)};
if (mouseTank) {
    this.onMouseDown = function() {
        if ((!(_root.sound.hitTest(_root._xmouse, _root._ymouse, false)) && !(_root.settings.hitTest(_root._xmouse, _root._ymouse, false)))) {
            fire = true;
        }
    };
    this.onMouseUp = function() {
        fire = false;
    };
}
onEnterFrame = function() {
    _reg8 = new Color(this.turret.background);
    _reg8.setRGB(this.turretColor);
    _reg11 = new Color(this.base.background);
    _reg11.setRGB(this.baseColor);
    this.scoreboard.tankIcon.setTurretColor(this.turretColor);
    this.scoreboard.tankIcon.setTracksColor(this.baseColor);
    if (mouseTank) {
        _reg6 = {x: _root.xMouse, y: _root.yMouse};
        _root.game.mazemc.globalToLocal(_reg6);
        deltaX = (_reg6.x - _x);
        deltaY = (_reg6.y - _y);
        deltaLength = Math.sqrt((Math.pow(deltaX, 2) + Math.pow(deltaY, 2)));
        _root.scopeCross._x = _root.xMouse;
        _root.scopeCross._y = _root.yMouse;
        if (((deltaLength > 60) && alive)) {
            _root.scopeCircle._x = ((_root.game._x + _x) + ((deltaX / deltaLength) * 60));
            _root.scopeCircle._y = ((_root.game._y + _y) + ((deltaY / deltaLength) * 60));
        } else {
            _root.scopeCircle._x = _root.xMouse;
            _root.scopeCircle._y = _root.yMouse;
        }
        if (_root.settingsUseNewMouseControl) {
            if (((deltaLength > 120) && alive)) {
                _root.scopeCircle.gotoAndStop(2);
            } else {
                _root.scopeCircle.gotoAndStop(1);
            }
        }
    }
    if (_root.frozen) {
        return;
    }
    if ((alive && !(_root.lockedControl(this, currentWeapon)))) {
        oldX = x;
        oldY = y;
        oldRot = _rotation;
        if (mouseTank) {
            if (_root.settingsUseNewMouseControl) {
                _reg4 = _rotation;
                _reg3 = undefined;
                _reg5 = false;
                _reg7 = (deltaLength < 120);
                if ((deltaX != 0)) {
                    if ((deltaX > 0)) {
                        _reg3 = (90 + ((Math.atan((deltaY / deltaX)) * 180) / 3.141592653589793));
                    } else {
                        _reg3 = (-90 + ((Math.atan((deltaY / deltaX)) * 180) / 3.141592653589793));
                    }
                } else {
                    if ((deltaY > 0)) {
                        _reg3 = 180;
                    } else {
                        if ((deltaY < 0)) {
                            _reg3 = 0;
                        } else {
                            _reg3 = _reg4;
                        }
                    }
                }
                _reg3 = (Math.round((_reg3 / turnSpeed)) * turnSpeed);
                if (((_reg7 && (Math.abs((_reg3 - _reg4)) > 90)) && (Math.abs((_reg3 - _reg4)) < 270))) {
                    _reg5 = true;
                    _reg3 = (_reg3 + 180);
                    if ((_reg3 > 180)) {
                        _reg3 = (_reg3 - 360);
                    }
                }
                if ((((_reg3 == 180) && (_reg4 < 0)) || ((_reg3 == -180) && (_reg4 > 0)))) {
                    _reg3 = (_reg3 * -1);
                }
                if ((_reg3 > (_reg4 + (turnSpeed - 1)))) {
                    if ((Math.abs((_reg3 - _reg4)) > 180)) {
                        turnLeft = true;
                        turnRight = false;
                    } else {
                        turnLeft = false;
                        turnRight = true;
                    }
                } else {
                    if ((_reg3 < (_reg4 - (turnSpeed - 1)))) {
                        if ((Math.abs((_reg3 - _reg4)) > 180)) {
                            turnLeft = false;
                            turnRight = true;
                        } else {
                            turnLeft = true;
                            turnRight = false;
                        }
                    } else {
                        turnLeft = false;
                        turnRight = false;
                    }
                }
            } else {
                if ((deltaX < 0)) {
                    if ((deltaY < 0)) {
                        aimAngle = (-3.141592653589793 + Math.atan((deltaY / deltaX)));
                    } else {
                        aimAngle = (3.141592653589793 + Math.atan((deltaY / deltaX)));
                    }
                } else {
                    if ((deltaX > 0)) {
                        aimAngle = Math.atan((deltaY / deltaX));
                    } else {
                        if ((deltaY < 0)) {
                            aimAngle = -1.5707963267948966;
                        } else {
                            aimAngle = 1.5707963267948966;
                        }
                    }
                }
                _rotation = (((aimAngle + 1.5707963267948966) * 180) / 3.141592653589793);
            }
            if (_root.settingsUseNewMouseControl) {
                if (((deltaLength > 60) && ((Math.abs((_reg3 - _reg4)) < 45) || (Math.abs((_reg3 - _reg4)) > 315)))) {
                    forward = !(_reg5);
                    backup = _reg5;
                } else {
                    forward = false;
                    backup = false;
                }
            } else {
                if ((deltaLength > 60)) {
                    forward = true;
                    backup = false;
                } else {
                    forward = false;
                    backup = false;
                }
            }
        } else {
            if (Key.isDown(KEYTURNLEFT)) {
                turnLeft = true;
            } else {
                turnLeft = false;
            }
            if (Key.isDown(KEYFORWARD)) {
                forward = true;
            } else {
                forward = false;
            }
            if (Key.isDown(KEYTURNRIGHT)) {
                turnRight = true;
            } else {
                turnRight = false;
            }
            if (Key.isDown(KEYBACKUP)) {
                backup = true;
            } else {
                backup = false;
            }
            if (Key.isDown(KEYFIRE)) {
                fire = true;
            } else {
                fire = false;
            }
        }
        if ((AI != undefined)) {
            if (AI.makeDecisionsAndUpdateGoal()) {
                AI.decideActionsToAchieveGoal();
            }
            AI.setInputToDoActions();
        }
        if (((_root.MYTANK != undefined) && (this != _root.MYTANK))) {
            turnLeft = _root.PLAYERS[username].turnLeft;
            forward = _root.PLAYERS[username].forward;
            turnRight = _root.PLAYERS[username].turnRight;
            backup = _root.PLAYERS[username].backup;
            fire = _root.PLAYERS[username].fire;
        }
        attemptToMove(forward, backup, turnLeft, turnRight);
        if (((fire && triggerReleased) && _root.weaponReady(this, currentWeapon))) {
            triggerReleased = false;
            _root.fireWeapon(this, currentWeapon);
        } else {
            if (!(fire)) {
                triggerReleased = true;
            }
        }
    }
    if ((equipment != undefined)) {
        if ((currentEquipment == "shield")) {
            if ((equipment.getDepth() < getDepth())) {
                equipment.swapDepths(_root.game.getNextHighestDepth());
            }
            equipment._x = _x;
            equipment._y = _y;
        }
    }
};
