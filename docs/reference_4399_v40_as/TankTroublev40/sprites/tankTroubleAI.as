// Source: 4399_TankTroublev40.swf | DefineSprite 'tankTroubleAI' (cid=272, frames=1)

// --- Frame 1 ---
function updateGoal(temp) {
    if ((myGoal.priority < temp.priority)) {
        myGoal = temp;
    }
}
function dodgeTrajectories(fieldx, fieldy, bullets, maxTimeToDodge, maxDistToDodge, maxCellDistToDodge, hitCheckInterval, checkBounce) {
    _reg41 = maxTimeToDodge;
    _reg16 = maxDistToDodge;
    _reg25 = {priority: 0};
    _reg21 = 0;
L_00062:
    if ((_reg21 < bullets.length)) {
        _reg7 = bullets[_reg21];
        _reg2 = _reg7.x;
        _reg3 = _reg7.y;
        _reg24 = Math.floor((_reg2 / _root.SCALE));
        _reg23 = Math.floor((_reg3 / _root.SCALE));
        if ((_root.distancesForMaze[fieldx][fieldy][_reg24][_reg23] <= maxCellDistToDodge)) {
            _reg8 = (_reg7.x + (_reg7.xSpeed * hitCheckInterval));
            _reg9 = (_reg7.y + (_reg7.ySpeed * hitCheckInterval));
            _reg17 = myTank.x;
            _reg18 = myTank.y;
            _reg19 = (((_reg8 - _reg2) * (_reg8 - _reg2)) + ((_reg9 - _reg3) * (_reg9 - _reg3)));
            _reg10 = ((((_reg17 - _reg2) * (_reg8 - _reg2)) + ((_reg18 - _reg3) * (_reg9 - _reg3))) / _reg19);
            if (((_reg10 > -1) && (_reg10 < _reg41))) {
                _reg11 = (_reg2 + (_reg10 * (_reg8 - _reg2)));
                _reg12 = (_reg3 + (_reg10 * (_reg9 - _reg3)));
                _reg4 = (_reg17 - _reg11);
                _reg5 = (_reg18 - _reg12);
                _reg6 = Math.sqrt(((_reg4 * _reg4) + (_reg5 * _reg5)));
                _reg15 = checkPathForCollision(_reg11, _reg12, (_reg4 / _reg6), (_reg5 / _reg6), 1, Math.ceil(_reg6), Math.ceil(_reg6));
                if (((_reg15 == undefined) && (_reg6 < _reg16))) {
                    _reg4 = (_reg8 - _reg11);
                    _reg5 = (_reg9 - _reg12);
                    _reg13 = Math.sqrt(((_reg4 * _reg4) + (_reg5 * _reg5)));
                    _reg15 = checkPathForCollision(_reg11, _reg12, (_reg4 / _reg13), (_reg5 / _reg13), 1, Math.ceil(_reg13), Math.ceil(_reg13));
                    if ((_reg15 == undefined)) {
                        _reg16 = Math.min(_reg16, _reg6);
                        goalId = (goalId + 1);
                        _reg25 = {goal: "dodgeBullet", x: _reg7.x, y: _reg7.y, closest: {x: _reg11, y: _reg12}, dist: _reg6, t: _reg10, dir: {x: (_reg8 - _reg2), y: (_reg9 - _reg3)}, maxTime: maxTimeToDodge, maxDist: maxDistToDodge, period: 10, priority: 1, updateContinuously: false, id: goalId};
                    }
                }
            }
            if (((_reg16 > (_root.SCALE / 4)) && checkBounce)) {
                _reg14 = checkPathForCollision(_reg2, _reg3, _reg7.xSpeed, _reg7.ySpeed, hitCheckInterval, 12, _reg7.lifetime);
                if ((_reg14 != undefined)) {
                    _reg2 = _reg14.x;
                    _reg3 = _reg14.y;
                    _reg8 = (_reg14.x + (_reg14.xSpeed * hitCheckInterval));
                    _reg9 = (_reg14.y + (_reg14.ySpeed * hitCheckInterval));
                    _reg19 = (((_reg8 - _reg2) * (_reg8 - _reg2)) + ((_reg9 - _reg3) * (_reg9 - _reg3)));
                    _reg10 = ((((_reg17 - _reg2) * (_reg8 - _reg2)) + ((_reg18 - _reg3) * (_reg9 - _reg3))) / _reg19);
                    if (((_reg10 > 0) && (_reg10 < (maxTimeToDodge - _reg14.t)))) {
                        _reg11 = (_reg2 + (_reg10 * (_reg8 - _reg2)));
                        _reg12 = (_reg3 + (_reg10 * (_reg9 - _reg3)));
                        _reg4 = (_reg17 - _reg11);
                        _reg5 = (_reg18 - _reg12);
                        _reg6 = Math.sqrt(((_reg4 * _reg4) + (_reg5 * _reg5)));
                        _reg15 = checkPathForCollision(_reg11, _reg12, (_reg4 / _reg6), (_reg5 / _reg6), 1, Math.ceil(_reg6), Math.ceil(_reg6));
                        if (((_reg15 == undefined) && (_reg6 < _reg16))) {
                            _reg4 = (_reg11 - _reg2);
                            _reg5 = (_reg12 - _reg3);
                            _reg13 = Math.sqrt(((_reg4 * _reg4) + (_reg5 * _reg5)));
                            _reg15 = checkPathForCollision(_reg2, _reg3, (_reg4 / _reg13), (_reg5 / _reg13), 1, Math.ceil(_reg13), Math.ceil(_reg13));
                            if ((_reg15 == undefined)) {
                                _reg16 = Math.min(_reg16, _reg6);
                                goalId = (goalId + 1);
                                _reg25 = {goal: "dodgeBullet", x: _reg7.x, y: _reg7.y, closest: {x: _reg11, y: _reg12}, dist: _reg6, t: (_reg10 + _reg14.t), dir: {x: (_reg8 - _reg2), y: (_reg9 - _reg3)}, maxTime: maxTimeToDodge, maxDist: maxDistToDodge, period: 10, priority: 1, updateContinuously: false, id: goalId};
                            }
                        }
                    }
                }
            }
        }
        _reg21 = (_reg21 + 1);
        goto L_00062;
    }
    return _reg25;
}
function tryToRetaliate() {
    if ((currentAggresiveness < (AGGRESIVENESS / 2))) {
        return;
    }
    _reg0 = myTank.currentWeapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00104;
        if ((_reg0 === "frag")) goto L_00496;
        if ((_reg0 === "gatling")) goto L_01132;
    } else {
        if ((myTank.bulletsFired < _root.settingsMaxBullets)) {
            _reg14 = myTank._rotation;
            _reg12 = false;
            _reg13 = _root.BULLETLIFETIME;
            _reg11 = (_root.MOVIEWIDTH + _root.MOVIEHEIGHT);
            _reg10 = checkBulletPath(_reg14);
            if ((_reg10.result == "HIT")) {
                _reg12 = true;
                if ((_reg10.time < _reg13)) {
                    _reg13 = _reg10.time;
                    _reg11 = 0;
                }
            } else {
                if (((_reg10.result == "NOTHING") && !(_reg12))) {
                    if ((_reg10.closest < _reg11)) {
                        _reg11 = _reg10.closest;
                    }
                }
            }
            if ((_reg12 || (_reg11 < (MAXCLOSESTDISTANCE / 2)))) {
                trace("Retaliate!");
                myActionsForGoal.push({action: "fireWeapon", delay: 1});
                currentAggresiveness = Math.max(0, (currentAggresiveness - 0.2));
            }
        }
        goto L_01137;
        if (myTank.fragFired) {
            _reg4 = myTank.lastFrag;
            _reg5 = (myTank.x - _reg4.x);
            _reg6 = (myTank.y - _reg4.y);
            _reg3 = Math.sqrt(((_reg5 * _reg5) + (_reg6 * _reg6)));
            _reg7 = checkPathForCollision(_reg4.x, _reg4.y, (_reg5 / _reg3), (_reg6 / _reg3), 1, Math.ceil(_reg3), Math.ceil(_reg3));
            if (((_reg7 != undefined) || (_reg3 >= FRAGBOMBSAFETYDIST))) {
                _reg2 = 0;
            L_00761:
                if ((_reg2 < _root.TANKS)) {
                    if ((_root.game[("tank" + _reg2)].alive && (_root.game[("tank" + _reg2)] != myTank))) {
                        _reg5 = (_root.game[("tank" + _reg2)].x - _reg4.x);
                        _reg6 = (_root.game[("tank" + _reg2)].y - _reg4.y);
                        _reg3 = Math.sqrt(((_reg5 * _reg5) + (_reg6 * _reg6)));
                        if ((_reg3 <= FRAGBOMBDETONATEDIST)) {
                            _reg7 = checkPathForCollision(_reg4.x, _reg4.y, (_reg5 / _reg3), (_reg6 / _reg3), 1, Math.ceil(_reg3), Math.ceil(_reg3));
                            if ((_reg7 == undefined)) {
                                myActionsForGoal.push({action: "fireWeapon", delay: 1});
                            }
                        }
                    }
                    _reg2 = (_reg2 + 1);
                    goto L_00761;
                }
            }
        }
        goto L_01137;
    }
}
function checkPathForCollision(x, y, xSpeed, ySpeed, hitCheckInterval, maxtime, lifetime) {
    lifetime = Math.min(maxtime, lifetime);
    t = 0;
L_00041:
    if ((lifetime > 0)) {
        i = 0;
    L_00077:
        if ((i < hitCheckInterval)) {
            previousX = x;
            previousY = y;
            x = (x + xSpeed);
            y = (y + ySpeed);
            if (_root.game.mazemc.hitTest((_root.game._x + x), (_root.game._y + y), true)) {
                x = previousX;
                y = previousY;
                x = (x - xSpeed);
                y = (y + ySpeed);
                if (_root.game.mazemc.hitTest((_root.game._x + x), (_root.game._y + y), true)) {
                    hitOnXInvert = true;
                } else {
                    hitOnXInvert = false;
                }
                x = previousX;
                y = previousY;
                x = (x + xSpeed);
                y = (y - ySpeed);
                if (_root.game.mazemc.hitTest((_root.game._x + x), (_root.game._y + y), true)) {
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
                return {x: x, y: y, xSpeed: xSpeed, ySpeed: ySpeed, t: t};
            }
            i = (i + 1);
            goto L_00077;
        }
        lifetime = (lifetime - 1);
        t = (t + 1);
        goto L_00041;
    }
    return;
}
function checkBulletPath(angle) {
    _reg2 = (myTank._x + (((Math.cos((((angle - 90) * 3.141593) / 180)) * _root.SCALE) * 4.5) / 16));
    _reg3 = (myTank._y + (((Math.sin((((angle - 90) * 3.141593) / 180)) * _root.SCALE) * 4.5) / 16));
    _reg4 = ((Math.cos((((angle - 90) * 3.141593) / 180)) * _root.BULLETSPEED) * (_root.SCALE / 50));
    _reg5 = ((Math.sin((((angle - 90) * 3.141593) / 180)) * _root.BULLETSPEED) * (_root.SCALE / 50));
    _reg7 = (_root.BULLETLIFETIME / 3);
    _reg11 = _root.BULLETDEADLY;
    _reg10 = (_root.MOVIEWIDTH + _root.MOVIEHEIGHT);
L_00419:
    if ((_reg7 > 0)) {
        i = 0;
    L_00455:
        if ((i < 1)) {
            previousX = _reg2;
            previousY = _reg3;
            _reg2 = (_reg2 + _reg4);
            _reg3 = (_reg3 + _reg5);
            if (_root.game.mazemc.hitTest((_root.game._x + _reg2), (_root.game._y + _reg3), true)) {
                _reg2 = previousX;
                _reg3 = previousY;
                _reg2 = (_reg2 - _reg4);
                _reg3 = (_reg3 + _reg5);
                if (_root.game.mazemc.hitTest((_root.game._x + _reg2), (_root.game._y + _reg3), true)) {
                    hitOnXInvert = true;
                } else {
                    hitOnXInvert = false;
                }
                _reg2 = previousX;
                _reg3 = previousY;
                _reg2 = (_reg2 + _reg4);
                _reg3 = (_reg3 - _reg5);
                if (_root.game.mazemc.hitTest((_root.game._x + _reg2), (_root.game._y + _reg3), true)) {
                    hitOnYInvert = true;
                } else {
                    hitOnYInvert = false;
                }
                if ((hitOnXInvert && !(hitOnYInvert))) {
                    _reg5 = (0 - _reg5);
                } else {
                    if ((hitOnYInvert && !(hitOnXInvert))) {
                        _reg4 = (0 - _reg4);
                    } else {
                        _reg4 = (0 - _reg4);
                        _reg5 = (0 - _reg5);
                    }
                }
                _reg2 = previousX;
                _reg3 = previousY;
                _reg2 = (_reg2 + _reg4);
                _reg3 = (_reg3 + _reg5);
            }
            i = (i + 1);
            goto L_00455;
        }
        if ((_reg11 == 0)) {
            var i = 0;
        L_01118:
            if ((i < _root.TANKS)) {
                if ((_root.game[("tank" + i)].alive && _root.game[("tank" + i)].hitTest((_root.game._x + _reg2), (_root.game._y + _reg3), false))) {
                    if (_root.game[("tank" + i)].hitTest((_root.game._x + _reg2), (_root.game._y + _reg3), true)) {
                        if ((_root.game[("tank" + i)] == myTank)) {
                            return {result: "SUICIDE", time: ((_root.BULLETLIFETIME / 3) - _reg7)};
                        } else {
                            return {result: "HIT", time: ((_root.BULLETLIFETIME / 3) - _reg7)};
                        }
                    }
                } else {
                    if ((_root.game[("tank" + i)].alive && (_root.game[("tank" + i)] != myTank))) {
                        _reg6 = (Math.abs((_root.game[("tank" + i)].x - _reg2)) + Math.abs((_root.game[("tank" + i)].y - _reg3)));
                        if ((_reg6 < MAXCLOSESTDISTANCE)) {
                            _reg9 = Math.floor((_reg2 / _root.SCALE));
                            _reg8 = Math.floor((_reg3 / _root.SCALE));
                            if ((_root.distancesForMaze[_root.tankFields[i].x][_root.tankFields[i].y][_reg9][_reg8] <= MAXCLOSESTCELLDISTANCE)) {
                                if ((_reg6 < _reg10)) {
                                    _reg10 = _reg6;
                                }
                            }
                        }
                    }
                }
                i = (i + 1);
                goto L_01118;
            }
        }
        if ((_reg11 > 0)) {
            _reg11 = (_reg11 - 1);
        }
        _reg7 = (_reg7 - 1);
        goto L_00419;
    }
    return {result: "NOTHING", time: (_root.BULLETLIFETIME / 3), closest: _reg10};
}
function pushActionsToFollowPath(path) {
    _reg2 = (path.length - 1);
L_00022:
    if ((_reg2 >= 1)) {
        myActionsForGoal.push({action: "driveToField", x: path[_reg2].x, y: path[_reg2].y});
        _reg2 = (_reg2 - 1);
        goto L_00022;
    }
    if ((path.length > 1)) {
        _reg6 = myTank._rotation;
        _reg5 = undefined;
        _reg4 = {x: (((path[1].x + 0.5) * _root.SCALE) - myTank._x), y: (((path[1].y + 0.5) * _root.SCALE) - myTank._y)};
        if ((_reg4.x != 0)) {
            if ((_reg4.x > 0)) {
                _reg5 = (90 + ((Math.atan((_reg4.y / _reg4.x)) * 180) / 3.141593));
            } else {
                _reg5 = (-90 + ((Math.atan((_reg4.y / _reg4.x)) * 180) / 3.141593));
            }
        } else {
            if ((_reg4.y > 0)) {
                _reg5 = 180;
            } else {
                if ((_reg4.y < 0)) {
                    _reg5 = 0;
                } else {
                    _reg5 = _reg6;
                }
            }
        }
    }
    myActionsForGoal.push({action: "driveToPos", x: ((path[0].x + 0.5) * _root.SCALE), y: ((path[0].y + 0.5) * _root.SCALE), canReverse: (path.length <= 2)});
}
function makeDecisionsAndUpdateGoal() {
    if ((myGoal.period > 0)) {
        myGoal.period = (myGoal.period - 1);
        return myGoal.updateContinuously;
    }
    myGoal.priority = (myGoal.priority * 0.9);
    oldGoal = myGoal;
    _reg10 = Math.floor((myTank._x / _root.SCALE));
    _reg9 = Math.floor((myTank._y / _root.SCALE));
    if (((_root.aliveCount > 1) && (myTank.currentWeapon == "bullet"))) {
        _reg28 = new Array();
        /* for-in enumerate */ __enum = _root.game.mazebg;
        /* expr */ null;
    L_00279:
        _reg0 = undefined;
        if ((0 != null)) {
            _reg48 = _reg0;
            if ((substring(_reg48, 0, 5) == "crate")) {
                _reg28.push(_root.game.mazebg[_reg48]);
            }
            goto L_00279;
        }
        _reg40 = MAXCELLDISTTOGOFORCRATE;
        _reg7 = {priority: 0};
        _reg12 = 0;
    L_00427:
        if ((_reg12 < _reg28.length)) {
            _reg24 = _reg28[_reg12];
            _reg25 = Math.floor((_reg24._x / _root.SCALE));
            _reg26 = Math.floor((_reg24._y / _root.SCALE));
            _reg3 = _root.distancesForMaze[_reg10][_reg9][_reg25][_reg26];
            if ((_reg3 <= _reg40)) {
                _reg40 = _reg3;
                goalId = (goalId + 1);
                _reg7 = {goal: "goForCrate", x: _reg25, y: _reg26, period: 10, priority: (((((MAXCELLDISTTOGOFORCRATE - _reg3) / MAXCELLDISTTOGOFORCRATE) * GREEDY) * (_root.settingsMaxBullets - myTank.bulletsFired)) / _root.settingsMaxBullets), updateContinuously: false, id: goalId};
            }
            _reg12 = (_reg12 + 1);
            goto L_00427;
        }
        updateGoal(_reg7);
    }
    _reg38 = new Array();
    /* for-in enumerate */ __enum = _root.game;
    /* expr */ null;
L_00770:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg47 = _reg0;
        if ((substring(_reg47, 0, 6) == "bullet")) {
            _reg38.push(_root.game[_reg47]);
        }
        goto L_00770;
    }
    _reg7 = dodgeTrajectories(_reg10, _reg9, _reg38, MAXTIMETODODGEBULLET, MAXDISTTODODGEBULLET, MAXCELLDISTTODODGEBULLET, _root.BULLETHITCHECKINTERVALS, true);
    updateGoal(_reg7);
    _reg27 = new Array();
    _reg46 = new Array();
    /* for-in enumerate */ __enum = _root.game;
    /* expr */ null;
L_00972:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg49 = _reg0;
        if ((substring(_reg49, 0, 4) == "frag")) {
            if ((substring(_reg49, 0, 12) == "fragfragment")) {
                if (_root.game[_reg49].active) {
                    _reg46.push(_root.game[_reg49]);
                }
                goto L_00972;
            }
            _reg27.push(_root.game[_reg49]);
        }
        goto L_00972;
    }
    _reg15 = MAXCELLDISTTODODGEFRAGBOMB;
    _reg12 = 0;
L_01180:
    if ((_reg12 < _reg27.length)) {
        _reg11 = _reg27[_reg12];
        _reg29 = Math.floor((_reg11.x / _root.SCALE));
        _reg31 = Math.floor((_reg11.y / _root.SCALE));
        _reg3 = _root.distancesForMaze[_reg10][_reg9][_reg29][_reg31];
        if ((_reg3 < _reg15)) {
            _reg15 = _reg3;
            goalId = (goalId + 1);
            _reg7 = {goal: "dodgeFragbomb", frag: _reg11, period: 10, priority: 1, updateContinuously: false, id: goalId};
        }
        _reg12 = (_reg12 + 1);
        goto L_01180;
    }
    updateGoal(_reg7);
    _reg7 = dodgeTrajectories(_reg10, _reg9, _reg46, MAXTIMETODODGEFRAGBOMBFRAGMENT, MAXDISTTODODGEFRAGBOMBFRAGMENT, MAXCELLDISTTODODGEFRAGBOMBFRAGMENT, _root.FRAGHITCHECKINTERVALS, false);
    updateGoal(_reg7);
    _reg38 = new Array();
    /* for-in enumerate */ __enum = _root.game;
    /* expr */ null;
L_01530:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg47 = _reg0;
        if ((substring(_reg47, 0, 13) == "gatlingBullet")) {
            _reg38.push(_root.game[_reg47]);
        }
        goto L_01530;
    }
    _reg7 = dodgeTrajectories(_reg10, _reg9, _reg38, MAXTIMETODODGEGATLINGBULLET, MAXDISTTODODGEGATLINGBULLET, MAXCELLDISTTODODGEGATLINGBULLET, _root.GATLINGHITCHECKINTERVALS, true);
    updateGoal(_reg7);
    _reg15 = MAXCELLDISTTODODGELASER;
    _reg7 = {priority: 0};
    _reg12 = 0;
L_01736:
    if ((_reg12 < _root.TANKS)) {
        if (((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)].currentEquipment == "aimer")) && (_root.game[("tank" + _reg12)] != myTank))) {
            _reg2 = _root.game[("tank" + _reg12)].equipment;
            if ((_reg2.hit == myTank)) {
                _reg15 = 0;
                goalId = (goalId + 1);
                _reg7 = {goal: "dodgeLaser", dir: {x: _reg2.hitXSpeed, y: _reg2.hitYSpeed}, owner: _root.game[("tank" + _reg12)], period: 10, priority: 1, updateContinuously: false, id: goalId};
            } else {
                if ((_reg2.hit == undefined)) {
                    _reg32 = Math.floor(((_reg2._x + _reg2.x) / _root.SCALE));
                    _reg30 = Math.floor(((_reg2._y + _reg2.y) / _root.SCALE));
                    _reg3 = _root.distancesForMaze[_reg10][_reg9][_reg32][_reg30];
                    if ((_reg3 <= _reg15)) {
                        _reg16 = checkPathForCollision((_reg2._x + _reg2.x), (_reg2._y + _reg2.y), _reg2.xSpeed, _reg2.ySpeed, _root.AIMERHITCHECKINTERVALS, 12, 12);
                        if ((_reg16 != undefined)) {
                            _reg13 = (_reg2._x + _reg2.x);
                            _reg14 = (_reg2._y + _reg2.y);
                            _reg18 = _reg16.x;
                            _reg19 = _reg16.y;
                            _reg34 = myTank.x;
                            _reg36 = myTank.y;
                            _reg37 = (((_reg18 - _reg13) * (_reg18 - _reg13)) + ((_reg19 - _reg14) * (_reg19 - _reg14)));
                            _reg17 = ((((_reg34 - _reg13) * (_reg18 - _reg13)) + ((_reg36 - _reg14) * (_reg19 - _reg14))) / _reg37);
                            if (((_reg17 > 0) && (_reg17 < 1))) {
                                _reg33 = Math.floor(((_reg13 + (_reg17 * (_reg18 - _reg13))) / _root.SCALE));
                                _reg35 = Math.floor(((_reg14 + (_reg17 * (_reg19 - _reg14))) / _root.SCALE));
                                _reg3 = _root.distancesForMaze[_reg10][_reg9][_reg33][_reg35];
                                if ((_reg3 <= _reg15)) {
                                    _reg15 = _reg3;
                                    goalId = (goalId + 1);
                                    _reg7 = {goal: "dodgeLaser", dir: {x: _reg16.xSpeed, y: _reg16.ySpeed}, owner: _root.game[("tank" + _reg12)], period: 10, priority: 1, updateContinuously: false, id: goalId};
                                }
                            }
                        } else {
                            _reg15 = _reg3;
                            goalId = (goalId + 1);
                            _reg7 = {goal: "dodgeLaser", dir: {x: _reg2.xSpeed, y: _reg2.ySpeed}, owner: _root.game[("tank" + _reg12)], period: 10, priority: 1, updateContinuously: false, id: goalId};
                        }
                    }
                }
            }
        }
        _reg12 = (_reg12 + 1);
        goto L_01736;
    }
    updateGoal(_reg7);
    _reg0 = myTank.currentWeapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_02998;
        if ((_reg0 === "frag")) goto L_03423;
        if ((_reg0 === "gatling")) goto L_04463;
    } else {
        if (((myTank.bulletsFired < _root.settingsMaxBullets) || (myTank.currentWeapon == "laser"))) {
            _reg12 = 0;
        L_03067:
            if ((_reg12 < _root.TANKS)) {
                if ((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)] != myTank))) {
                    _reg8 = _root.getShortestPathWithDistances(_root.maze, _root.distancesForMaze[_reg10][_reg9], _reg10, _reg9, _root.tankFields[_reg12].x, _root.tankFields[_reg12].y);
                    if ((_reg8.length < LONGESTPATHTOSHOOT)) {
                        goalId = (goalId + 1);
                        _reg7 = {goal: "shootAfter", target: _root.game[("tank" + _reg12)], period: 10, priority: ((_reg8.length > LONGESTPATHTONOTHESITATETOSHOOT) ? (((LONGESTPATHTOSHOOT - _reg8.length) / LONGESTPATHTOSHOOT) * currentAggresiveness) : 1), updateContinuously: false, id: goalId};
                        updateGoal(_reg7);
                    }
                }
                _reg12 = (_reg12 + 1);
                goto L_03067;
            }
        }
        goto L_04854;
        if (!(myTank.fragFired)) {
            _reg12 = 0;
        L_03459:
            if ((_reg12 < _root.TANKS)) {
                if ((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)] != myTank))) {
                    _reg8 = _root.getShortestPathWithDistances(_root.maze, _root.distancesForMaze[_reg10][_reg9], _reg10, _reg9, _root.tankFields[_reg12].x, _root.tankFields[_reg12].y);
                    if ((_reg8.length < LONGESTPATHTOSHOOT)) {
                        goalId = (goalId + 1);
                        _reg7 = {goal: "shootAfter", target: _root.game[("tank" + _reg12)], period: 10, priority: ((_reg8.length > LONGESTPATHTONOTHESITATETOSHOOT) ? (((LONGESTPATHTOSHOOT - _reg8.length) / LONGESTPATHTOSHOOT) * currentAggresiveness) : 1), updateContinuously: false, id: goalId};
                        updateGoal(_reg7);
                    }
                }
                _reg12 = (_reg12 + 1);
                goto L_03459;
            }
        } else {
            _reg11 = myTank.lastFrag;
            _reg22 = (myTank.x - _reg11.x);
            _reg23 = (myTank.y - _reg11.y);
            _reg3 = Math.sqrt(((_reg22 * _reg22) + (_reg23 * _reg23)));
            _reg39 = checkPathForCollision(_reg11.x, _reg11.y, (_reg22 / _reg3), (_reg23 / _reg3), 1, Math.ceil(_reg3), Math.ceil(_reg3));
            if (((_reg39 != undefined) || (_reg3 >= FRAGBOMBSAFETYDIST))) {
                _reg12 = 0;
            L_04062:
                if ((_reg12 < _root.TANKS)) {
                    if ((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)] != myTank))) {
                        _reg22 = (_root.game[("tank" + _reg12)].x - _reg11.x);
                        _reg23 = (_root.game[("tank" + _reg12)].y - _reg11.y);
                        _reg3 = Math.sqrt(((_reg22 * _reg22) + (_reg23 * _reg23)));
                        if ((_reg3 <= FRAGBOMBDETONATEDIST)) {
                            _reg39 = checkPathForCollision(_reg11.x, _reg11.y, (_reg22 / _reg3), (_reg23 / _reg3), 1, Math.ceil(_reg3), Math.ceil(_reg3));
                            if ((_reg39 == undefined)) {
                                goalId = (goalId + 1);
                                _reg7 = {goal: "detonate", period: 1, priority: 1, updateContiuously: false, id: goalId};
                                updateGoal(_reg7);
                            }
                        }
                    }
                    _reg12 = (_reg12 + 1);
                    goto L_04062;
                }
            }
        }
        goto L_04854;
        if (myTank.gatlingReady) {
            _reg12 = 0;
        L_04498:
            if ((_reg12 < _root.TANKS)) {
                if ((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)] != myTank))) {
                    _reg8 = _root.getShortestPathWithDistances(_root.maze, _root.distancesForMaze[_reg10][_reg9], _reg10, _reg9, _root.tankFields[_reg12].x, _root.tankFields[_reg12].y);
                    if ((_reg8.length < LONGESTPATHTOSHOOT)) {
                        goalId = (goalId + 1);
                        _reg7 = {goal: "sprayBullets", target: _root.game[("tank" + _reg12)], period: 15, priority: ((_reg8.length > LONGESTPATHTONOTHESITATETOSHOOT) ? (((LONGESTPATHTOSHOOT - _reg8.length) / LONGESTPATHTOSHOOT) * currentAggresiveness) : 1), updateContinuously: false, id: goalId};
                        updateGoal(_reg7);
                    }
                }
                _reg12 = (_reg12 + 1);
                goto L_04498;
            }
        }
    }
    if ((((_root.aliveCount > 1) && (myTank.currentWeapon == "bullet")) && (myTank.bulletsFired == _root.settingsMaxBullets))) {
        _reg5 = new Array((_root.maze.length - 1));
        _reg12 = 0;
    L_04988:
        if ((_reg12 < _reg5.length)) {
            _reg5[_reg12] = new Array((_root.maze[_reg12].length - 1));
            _reg12 = (_reg12 + 1);
            goto L_04988;
        }
        _reg6 = 0;
    L_05083:
        if ((_reg6 < _reg5.length)) {
            _reg4 = 0;
        L_05117:
            if ((_reg4 < _reg5[0].length)) {
                _reg5[_reg6][_reg4] = 0;
                _reg4 = (_reg4 + 1);
                goto L_05117;
            }
            _reg6 = (_reg6 + 1);
            goto L_05083;
        }
        _reg12 = 0;
    L_05219:
        if ((_reg12 < _root.TANKS)) {
            if (((_root.game[("tank" + _reg12)].alive && (_root.game[("tank" + _reg12)] != myTank)) && (_root.game[("tank" + _reg12)].bulletsFired != _root.settingsMaxBullets))) {
                _reg21 = _root.distancesForMaze[_root.tankFields[_reg12].x][_root.tankFields[_reg12].y];
                _reg6 = 0;
            L_05411:
                if ((_reg6 < _reg5.length)) {
                    _reg4 = 0;
                L_05445:
                    if ((_reg4 < _reg5[0].length)) {
                        _reg5[_reg6][_reg4] = (_reg5[_reg6][_reg4] + _reg21[_reg6][_reg4]);
                        _reg4 = (_reg4 + 1);
                        goto L_05445;
                    }
                    _reg6 = (_reg6 + 1);
                    goto L_05411;
                }
            }
            _reg12 = (_reg12 + 1);
            goto L_05219;
        }
        if ((_reg5[_reg10][_reg9] < LONGESTPATHTORUN)) {
            goalId = (goalId + 1);
            _reg7 = {goal: "runAway", dist: _reg5, period: 10, priority: ((((LONGESTPATHTORUN - _reg5[_reg10][_reg9]) / LONGESTPATHTORUN) * COWARDNESS) * (myTank.bulletsFired / _root.settingsMaxBullets)), updateContinuously: false, id: goalId};
            updateGoal(_reg7);
        }
    }
    if (myTank.hitSomething) {
        stuckTime = Math.min((stuckTime + 1), MAXSTUCKTIME);
    } else {
        stuckTime = 0;
    }
    goalId = (goalId + 1);
    _reg7 = {goal: "backAway", period: 5, priority: (stuckTime / (MAXSTUCKTIME - 0.1)), updateContinuously: false, id: goalId};
    updateGoal(_reg7);
    if ((_root.aliveCount > 1)) {
        _reg20 = random(_root.TANKS);
    L_05919:
        if (((_root.game[("tank" + _reg20)] == myTank) || !(_root.game[("tank" + _reg20)].alive))) {
            _reg20 = random(_root.TANKS);
            goto L_05919;
        }
        if ((_root.game[("tank" + _reg20)] != myTank)) {
            goalId = (goalId + 1);
            _reg7 = {goal: "driveTo", period: 10, priority: IDLEDRIVETOWARDENEMYPRIORITY, x: _root.tankFields[_reg20].x, y: _root.tankFields[_reg20].y, updateContinuously: false, id: goalId};
            updateGoal(_reg7);
        }
    }
    if ((oldGoal.id != myGoal.id)) {
        _reg0 = myGoal.goal;
        if ((_reg0 !== "shootAfter")) {
            if ((_reg0 === "sprayBullets")) goto L_06406;
            if ((_reg0 === "detonate")) goto L_06475;
            if ((_reg0 === "runAway")) goto L_06528;
            if ((_reg0 === "backAway")) goto L_06539;
            if ((_reg0 === "driveTo")) goto L_06544;
            if ((_reg0 === "dodgeBullet")) goto L_06584;
            if ((_reg0 === "dodgeFragbomb")) goto L_06624;
            if ((_reg0 === "dodgeLaser")) goto L_06629;
            if ((_reg0 === "driveAfter")) goto L_06634;
            if ((_reg0 === "goForCrate")) goto L_06639;
        } else {
            trace(("Goal: Shoot after " + myGoal.target));
            currentAggresiveness = Math.max(0, (currentAggresiveness - 0.2));
            goto L_06644;
            trace(("Goal: Spray bullets at " + myGoal.target));
            currentAggresiveness = Math.max(0, (currentAggresiveness - 0.1));
            goto L_06644;
            currentAggresiveness = Math.max(0, (currentAggresiveness - 0.1));
            goto L_06644;
            trace("Goal: Run away");
            goto L_06644;
            goto L_06644;
            trace(((("Goal: Drive to " + myGoal.x) + ", ") + myGoal.y));
            goto L_06644;
            trace(((("Goal: Dodge bullet at " + myGoal.x) + ", ") + myGoal.y));
            goto L_06644;
            goto L_06644;
            goto L_06644;
            goto L_06644;
        }
        return true;
    }
    currentAggresiveness = Math.min(AGGRESIVENESS, (currentAggresiveness + (AGGRESIVENESS / 50)));
    return myGoal.updateContinuously;
}
function decideActionsToAchieveGoal() {
    myActionsForGoal = new Array();
    _reg10 = Math.floor((myTank._x / _root.SCALE));
    _reg11 = Math.floor((myTank._y / _root.SCALE));
    _reg0 = myGoal.goal;
    if ((_reg0 !== "shootAfter")) {
        if ((_reg0 === "sprayBullets")) goto L_01613;
        if ((_reg0 === "detonate")) goto L_02371;
        if ((_reg0 === "driveTo")) goto L_02414;
        if ((_reg0 === "runAway")) goto L_02514;
        if ((_reg0 === "backAway")) goto L_02595;
        if ((_reg0 === "dodgeBullet")) goto L_03263;
        if ((_reg0 === "dodgeFragbomb")) goto L_05062;
        if ((_reg0 === "dodgeLaser")) goto L_05355;
        if ((_reg0 === "goForCrate")) goto L_05551;
        if ((_reg0 === "idle")) goto L_05786;
    } else {
        _reg4 = myTank._rotation;
        _reg8 = false;
        _reg7 = _root.BULLETLIFETIME;
        _reg6 = (_root.MOVIEWIDTH + _root.MOVIEHEIGHT);
        _reg2 = myTank._rotation;
        _reg12 = (myGoal.target.x - myTank.x);
        _reg13 = (myGoal.target.y - myTank.y);
        _reg19 = Math.sqrt(((_reg12 * _reg12) + (_reg13 * _reg13)));
        _reg28 = checkPathForCollision(myTank.x, myTank.y, (_reg12 / _reg19), (_reg13 / _reg19), 1, Math.ceil(_reg19), Math.ceil(_reg19));
        if ((_reg28 == undefined)) {
            _reg8 = true;
            _reg6 = 0;
            if ((_reg12 != 0)) {
                if ((_reg12 > 0)) {
                    _reg4 = (90 + ((Math.atan((_reg13 / _reg12)) * 180) / 3.141593));
                } else {
                    _reg4 = (-90 + ((Math.atan((_reg13 / _reg12)) * 180) / 3.141593));
                }
            } else {
                if ((_reg13 > 0)) {
                    _reg4 = 180;
                } else {
                    if ((_reg13 < 0)) {
                        _reg4 = 0;
                    } else {
                        _reg4 = _reg2;
                    }
                }
            }
            trace(("Set shot to be a direct hitter with angle " + _reg4));
        }
        if (!(_reg8)) {
            _reg5 = 1;
        L_00890:
            if ((_reg5 <= 3)) {
                _reg3 = checkBulletPath(_reg2);
                if ((_reg3.result == "HIT")) {
                    _reg8 = true;
                    if ((_reg3.time < _reg7)) {
                        _reg7 = _reg3.time;
                        _reg6 = 0;
                        _reg4 = _reg2;
                    }
                } else {
                    if (((_reg3.result == "NOTHING") && !(_reg8))) {
                        if ((_reg3.closest < _reg6)) {
                            _reg6 = _reg3.closest;
                            _reg4 = _reg2;
                        }
                    }
                }
                if ((Math.random() < 0.5)) {
                    _reg2 = (_reg2 + ((myTank.turnSpeed * _reg5) * _reg5));
                } else {
                    _reg2 = (_reg2 - ((myTank.turnSpeed * _reg5) * _reg5));
                }
                if ((_reg2 < -180)) {
                    _reg2 = (360 + _reg2);
                }
                if ((_reg2 > 180)) {
                    _reg2 = (_reg2 - 360);
                }
                _reg5 = (_reg5 + 1);
                goto L_00890;
            }
        }
        trace(myTank.currentWeapon);
        if (!(_reg8)) {
            /* expr */ (_reg6 < (MAXCLOSESTDISTANCE / ((myTank.currentWeapon != "laser") ? 1 : 2)));
        }
        if (_reg8) {
            myActionsForGoal.push({action: "fireWeapon", delay: 5});
            myActionsForGoal.push({action: "turnTo", angle: _reg4});
        } else {
            if ((_reg4 != myTank._rotation)) {
                myActionsForGoal.push({action: "turnTo", angle: _reg4});
            } else {
                _reg4 = (myTank._rotation + 180);
                if ((_reg4 > 180)) {
                    _reg4 = (_reg4 - 360);
                }
                myActionsForGoal.push({action: "turnTo", angle: _reg4});
            }
        }
        goto L_05822;
        _reg4 = myTank._rotation;
        _reg8 = false;
        _reg7 = _root.GATLINGLIFETIME;
        _reg6 = (_root.MOVIEWIDTH + _root.MOVIEHEIGHT);
        _reg2 = myTank._rotation;
        _reg5 = 1;
    L_01705:
        if ((_reg5 <= 3)) {
            _reg3 = checkBulletPath(_reg2);
            if ((_reg3.result == "HIT")) {
                _reg8 = true;
                if ((_reg3.time < _reg7)) {
                    _reg7 = _reg3.time;
                    _reg6 = 0;
                    _reg4 = _reg2;
                }
            } else {
                if (((_reg3.result == "NOTHING") && !(foundGoodShot))) {
                    if ((_reg3.closest < _reg6)) {
                        _reg6 = _reg3.closest;
                        _reg4 = _reg2;
                    }
                }
            }
            if ((Math.random() < 0.5)) {
                _reg2 = (_reg2 + ((myTank.turnSpeed * _reg5) * _reg5));
            } else {
                _reg2 = (_reg2 - ((myTank.turnSpeed * _reg5) * _reg5));
            }
            if ((_reg2 < -180)) {
                _reg2 = (360 + _reg2);
            }
            if ((_reg2 > 180)) {
                _reg2 = (_reg2 - 360);
            }
            _reg5 = (_reg5 + 1);
            goto L_01705;
        }
        if ((_reg8 || (_reg6 < MAXCLOSESTDISTANCE))) {
            myActionsForGoal.push({action: "fireWeapon", delay: 75});
            myActionsForGoal.push({action: "turnTo", angle: _reg4});
        } else {
            if ((_reg4 != myTank._rotation)) {
                myActionsForGoal.push({action: "turnTo", angle: _reg4});
            } else {
                _reg4 = (myTank._rotation + 180);
                if ((_reg4 > 180)) {
                    _reg4 = (_reg4 - 360);
                }
                myActionsForGoal.push({action: "turnTo", angle: _reg4});
            }
        }
        goto L_05822;
        myActionsForGoal.push({action: "fireWeapon", delay: 1});
        goto L_05822;
        _reg17 = _root.distancesForMaze[_reg10][_reg11];
        _reg14 = _root.getShortestPathWithDistances(_root.maze, _reg17, _reg10, _reg11, myGoal.x, myGoal.y);
        pushActionsToFollowPath(_reg14);
        goto L_05822;
        _reg17 = myGoal.dist;
        _reg9 = _root.followGradientPathWithDistancesAndDeadEnds(_root.maze, _reg17, _root.deadEnds, _reg10, _reg11, 5);
        pushActionsToFollowPath(_reg9);
        goto L_05822;
        myActionsForGoal.push({action: "driveToPos", x: ((_reg10 + 0.5) * _root.SCALE), y: ((_reg11 + 0.5) * _root.SCALE), canReverse: false});
        if (myTank.expandedHitCheck(myTank.hitPointsFront, 1.1)) {
            if (myTank.expandedHitCheck(myTank.hitPointsRear, 1.1)) {
                if (myTank.expandedHitCheck(myTank.hitPointsLeft, 1.3)) {
                    myActionsForGoal.push({action: "backupAndTurn", dist: 5, dir: "left"});
                } else {
                    myActionsForGoal.push({action: "backupAndTurn", dist: 5, dir: "right"});
                }
            } else {
                myActionsForGoal.push({action: "backup", dist: 3});
            }
        } else {
            if (myTank.expandedHitCheck(myTank.hitPointsRear, 1.1)) {
                if (myTank.expandedHitCheck(myTank.hitPointsFront, 1.1)) {
                    if (myTank.expandedHitCheck(myTank.hitPointsLeft, 1.3)) {
                        myActionsForGoal.push({action: "backupAndTurn", dist: 5, dir: "left"});
                    } else {
                        myActionsForGoal.push({action: "backupAndTurn", dist: 5, dir: "right"});
                    }
                } else {
                    myActionsForGoal.push({action: "forward", dist: 3});
                }
            } else {
                myActionsForGoal.push({action: "backup", dist: 3});
            }
        }
        goto L_05822;
        _reg26 = Math.floor((myGoal.x / _root.SCALE));
        _reg24 = Math.floor((myGoal.y / _root.SCALE));
        _reg9 = _root.followGradientPathWithDistancesAndDeadEnds(_root.maze, _root.distancesForMaze[_reg26][_reg24], _root.deadEnds, _reg10, _reg11, 5);
        if ((((myGoal.t < (myGoal.maxTime / 3)) && (myGoal.dist < (myGoal.maxDist / 5))) || (_reg9.length <= 1))) {
            if (((_reg9.length <= 1) && !(((myGoal.t < (myGoal.maxTime / 3)) && (myGoal.dist < (myGoal.maxDist / 5)))))) {
                trace("I was cornered!");
            }
            _reg20 = myTank._rotation;
            if ((myGoal.dir.x != 0)) {
                if ((myGoal.dir.x > 0)) {
                    _reg4 = (90 + ((Math.atan((myGoal.dir.y / myGoal.dir.x)) * 180) / 3.141593));
                } else {
                    _reg4 = (-90 + ((Math.atan((myGoal.dir.y / myGoal.dir.x)) * 180) / 3.141593));
                }
            } else {
                if ((myGoal.dir.y > 0)) {
                    _reg4 = 180;
                } else {
                    if ((myGoal.dir.y < 0)) {
                        _reg4 = 0;
                    } else {
                        _reg4 = _reg20;
                    }
                }
            }
            if (((Math.abs((_reg4 - _reg20)) > 90) && (Math.abs((_reg4 - _reg20)) < 270))) {
                _reg4 = (_reg4 + 180);
                if ((_reg4 > 180)) {
                    _reg4 = (_reg4 - 360);
                }
            }
            _reg4 = (Math.round((_reg4 / myTank.turnSpeed)) * myTank.turnSpeed);
            myActionsForGoal.push({action: "turnTo", angle: _reg4});
            if ((myGoal.dist < (_root.SCALE / 4))) {
                _reg21 = Math.sqrt(((myGoal.dir.x * myGoal.dir.x) + (myGoal.dir.y * myGoal.dir.y)));
                _reg18 = {x: ((0 - myGoal.dir.y) / _reg21), y: (myGoal.dir.x / _reg21)};
                _reg16 = {x: (myGoal.closest.x + ((_reg18.x * _root.SCALE) / 2)), y: (myGoal.closest.y + ((_reg18.y * _root.SCALE) / 2))};
                _reg15 = {x: (myGoal.closest.x - ((_reg18.x * _root.SCALE) / 2)), y: (myGoal.closest.y - ((_reg18.y * _root.SCALE) / 2))};
                _reg27 = Math.sqrt((((myTank.x - _reg16.x) * (myTank.x - _reg16.x)) + ((myTank.y - _reg16.y) * (myTank.y - _reg16.y))));
                _reg25 = Math.sqrt((((myTank.x - _reg15.x) * (myTank.x - _reg15.x)) + ((myTank.y - _reg15.y) * (myTank.y - _reg15.y))));
                if ((_reg27 < _reg25)) {
                    myActionsForGoal.push({action: "driveToPos", x: _reg16.x, y: _reg16.y, canReverse: true});
                } else {
                    myActionsForGoal.push({action: "driveToPos", x: _reg15.x, y: _reg15.y, canReverse: true});
                }
            }
        } else {
            pushActionsToFollowPath(_reg9);
        }
        tryToRetaliate();
        goto L_05822;
        _reg22 = Math.floor((myGoal.frag.x / _root.SCALE));
        _reg23 = Math.floor((myGoal.frag.y / _root.SCALE));
        _reg9 = _root.followGradientPathWithDistancesAndDeadEnds(_root.maze, _root.distancesForMaze[_reg22][_reg23], _root.deadEnds, _reg10, _reg11, 5);
        if ((_reg9.length > 1)) {
            pushActionsToFollowPath(_reg9);
        } else {
            _reg9 = _root.followGradientPathWithDistances(_root.maze, _root.distancesForMaze[_reg22][_reg23], _reg10, _reg11, 5);
            pushActionsToFollowPath(_reg9);
        }
        tryToRetaliate();
        goto L_05822;
        _reg29 = Math.floor((myGoal.owner.x / _root.SCALE));
        _reg30 = Math.floor((myGoal.owner.y / _root.SCALE));
        _reg9 = _root.followGradientPathWithDistancesAndDeadEnds(_root.maze, _root.distancesForMaze[_reg29][_reg30], _root.deadEnds, _reg10, _reg11, 2);
        pushActionsToFollowPath(_reg9);
        tryToRetaliate();
        goto L_05822;
        _reg17 = _root.distancesForMaze[_reg10][_reg11];
        _reg14 = _root.getShortestPathWithDistances(_root.maze, _reg17, _reg10, _reg11, myGoal.x, myGoal.y);
        myActionsForGoal.push({action: "driveToPos", x: ((_reg14[(_reg14.length - 1)].x + 0.5) * _root.SCALE), y: ((_reg14[(_reg14.length - 1)].y + 0.5) * _root.SCALE), canReverse: true});
        pushActionsToFollowPath(_reg14);
        goto L_05822;
        myActionsForGoal.push({action: "idle"});
    }
}
function setInputToDoActions() {
    _reg7 = Math.floor((myTank._x / _root.SCALE));
    _reg6 = Math.floor((myTank._y / _root.SCALE));
    action = myActionsForGoal.pop();
    _reg0 = action.action;
    if ((_reg0 !== "driveToField")) {
        if ((_reg0 === "turnTo")) goto L_00452;
        if ((_reg0 === "fireWeapon")) goto L_00543;
        if ((_reg0 === "driveToPos")) goto L_00626;
        if ((_reg0 === "forward")) goto L_00788;
        if ((_reg0 === "forwardAndTurn")) goto L_00871;
        if ((_reg0 === "backup")) goto L_00949;
        if ((_reg0 === "backupAndTurn")) goto L_01032;
        if ((_reg0 === "idle")) goto L_01115;
    } else {
        if (((Math.abs((myTank._x - ((action.x + 0.5) * _root.SCALE))) > (_root.SCALE / 3)) || (Math.abs((myTank._y - ((action.y + 0.5) * _root.SCALE))) > (_root.SCALE / 3)))) {
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if ((Math.abs((myTank._rotation - action.angle)) >= myTank.turnSpeed)) {
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if ((action.delay != 0)) {
            action.delay = (action.delay - 1);
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if (((Math.abs((myTank._x - action.x)) > (_root.SCALE / 4)) || (Math.abs((myTank._y - action.y)) > (_root.SCALE / 4)))) {
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if ((action.dist != 0)) {
            action.dist = (action.dist - 1);
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if ((action.dist != 0)) {
            action.dist = (action.dist - 1);
            myActionsForGoal.push(action);
        }
        if ((action.dist != 0)) {
            action.dist = (action.dist - 1);
            myActionsForGoal.push(action);
        }
        goto L_01144;
        if ((action.dist != 0)) {
            action.dist = (action.dist - 1);
            myActionsForGoal.push(action);
        }
        goto L_01144;
        myActionsForGoal.push(action);
    }
    action = myActionsForGoal[(myActionsForGoal.length - 1)];
    _reg0 = action.action;
    if ((_reg0 !== "driveToField")) {
        if ((_reg0 === "turnTo")) goto L_01937;
        if ((_reg0 === "fireWeapon")) goto L_02286;
        if ((_reg0 === "driveToPos")) goto L_02361;
        if ((_reg0 === "forward")) goto L_03627;
        if ((_reg0 === "forwardAndTurn")) goto L_03702;
        if ((_reg0 === "backup")) goto L_03803;
        if ((_reg0 === "backupAndTurn")) goto L_03878;
        if ((_reg0 === "idle")) goto L_03979;
    } else {
        _reg3 = myTank._rotation;
        _reg2 = undefined;
        if ((_reg7 > action.x)) {
            _reg2 = -90;
        } else {
            if ((_reg7 < action.x)) {
                _reg2 = 90;
            } else {
                if ((_reg6 > action.y)) {
                    _reg2 = 0;
                } else {
                    if ((_reg6 < action.y)) {
                        _reg2 = 180;
                    } else {
                        _reg2 = _reg3;
                    }
                }
            }
        }
        if ((_reg2 > _reg3)) {
            if ((Math.abs((_reg2 - _reg3)) > 180)) {
                myTank.turnLeft = true;
                myTank.turnRight = false;
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = true;
            }
        } else {
            if ((_reg2 < _reg3)) {
                if ((Math.abs((_reg2 - _reg3)) > 180)) {
                    myTank.turnLeft = false;
                    myTank.turnRight = true;
                } else {
                    myTank.turnLeft = true;
                    myTank.turnRight = false;
                }
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = false;
            }
        }
        if (((Math.abs((_reg2 - _reg3)) > 90) && (Math.abs((_reg2 - _reg3)) < 270))) {
            myTank.forward = false;
            myTank.backup = false;
        } else {
            myTank.forward = true;
            myTank.backup = false;
        }
        myTank.fire = false;
        goto L_04150;
        _reg3 = myTank._rotation;
        _reg2 = action.angle;
        if ((_reg2 > _reg3)) {
            if ((Math.abs((_reg2 - _reg3)) > 180)) {
                myTank.turnLeft = true;
                myTank.turnRight = false;
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = true;
            }
        } else {
            if ((_reg2 < _reg3)) {
                if ((Math.abs((_reg2 - _reg3)) > 180)) {
                    myTank.turnLeft = false;
                    myTank.turnRight = true;
                } else {
                    myTank.turnLeft = true;
                    myTank.turnRight = false;
                }
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = false;
            }
        }
        myTank.forward = false;
        myTank.backup = false;
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = false;
        myTank.turnRight = false;
        myTank.forward = false;
        myTank.backup = false;
        myTank.fire = true;
        goto L_04150;
        _reg3 = myTank._rotation;
        _reg5 = false;
        _reg4 = {x: (action.x - myTank._x), y: (action.y - myTank._y)};
        if ((_reg4.x != 0)) {
            if ((_reg4.x > 0)) {
                _reg2 = (90 + ((Math.atan((_reg4.y / _reg4.x)) * 180) / 3.141593));
            } else {
                _reg2 = (-90 + ((Math.atan((_reg4.y / _reg4.x)) * 180) / 3.141593));
            }
        } else {
            if ((_reg4.y > 0)) {
                _reg2 = 180;
            } else {
                if ((_reg4.y < 0)) {
                    _reg2 = 0;
                } else {
                    _reg2 = _reg3;
                }
            }
        }
        _reg2 = (myTank.turnSpeed * Math.round((_reg2 / myTank.turnSpeed)));
        if (action.canReverse) {
            if (((Math.abs((_reg2 - _reg3)) > 90) && (Math.abs((_reg2 - _reg3)) < 270))) {
                _reg5 = true;
                _reg2 = (_reg2 + 180);
                if ((_reg2 > 180)) {
                    _reg2 = (_reg2 - 360);
                }
            }
        }
        if ((_reg2 > _reg3)) {
            if ((Math.abs((_reg2 - _reg3)) > 180)) {
                myTank.turnLeft = ((Math.abs((_reg2 - _reg3)) < (360 - myTank.turnSpeed)) ? true : false);
                myTank.turnRight = false;
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = ((Math.abs((_reg2 - _reg3)) > myTank.turnSpeed) ? true : false);
            }
        } else {
            if ((_reg2 < _reg3)) {
                if ((Math.abs((_reg2 - _reg3)) > 180)) {
                    myTank.turnLeft = false;
                    myTank.turnRight = ((Math.abs((_reg2 - _reg3)) < (360 - myTank.turnSpeed)) ? true : false);
                } else {
                    myTank.turnLeft = ((Math.abs((_reg2 - _reg3)) > myTank.turnSpeed) ? true : false);
                    myTank.turnRight = false;
                }
            } else {
                myTank.turnLeft = false;
                myTank.turnRight = false;
            }
        }
        if (((Math.abs((_reg2 - _reg3)) > 45) && (Math.abs((_reg2 - _reg3)) < 315))) {
            myTank.forward = false;
            myTank.backup = false;
        } else {
            myTank.forward = !(_reg5);
            myTank.backup = _reg5;
        }
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = false;
        myTank.turnRight = false;
        myTank.forward = true;
        myTank.backup = false;
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = (action.dir == "left");
        myTank.turnRight = (action.dir == "right");
        myTank.forward = true;
        myTank.backup = false;
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = false;
        myTank.turnRight = false;
        myTank.forward = false;
        myTank.backup = true;
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = (action.dir == "left");
        myTank.turnRight = (action.dir == "right");
        myTank.forward = false;
        myTank.backup = true;
        myTank.fire = false;
        goto L_04150;
        myTank.turnLeft = false;
        myTank.turnRight = false;
        myTank.forward = false;
        myTank.backup = false;
        myTank.fire = false;
        goto L_04150;
    }
    myTank.turnLeft = false;
    myTank.turnRight = false;
    myTank.forward = false;
    myTank.backup = false;
    myTank.fire = false;
    myGoal.period = 0;
}
var myTank;
var myGoal = {goal: "idle", priority: 0, period: 15, id: 0, updateContinuously: true};
var myActionsForGoal;
AGGRESIVENESS = 0.5;
COWARDNESS = 0.7;
GREEDY = 1;
LONGESTPATHTOSHOOT = 7;
LONGESTPATHTONOTHESITATETOSHOOT = 2;
FRAGBOMBSAFETYDIST = (3 * _root.SCALE);
FRAGBOMBDETONATEDIST = (3 * _root.SCALE);
LONGESTPATHTORUN = 10;
MAXSTUCKTIME = 1;
stuckTime = 0;
currentAggresiveness = AGGRESIVENESS;
IDLEDRIVETOWARDENEMYPRIORITY = 0.1;
IDLEDRIVEPRIORITY = 0.1;
MAXCLOSESTCELLDISTANCE = 2;
MAXCLOSESTDISTANCE = (_root.SCALE * MAXCLOSESTCELLDISTANCE);
MAXTIMETODODGEBULLET = 75;
MAXDISTTODODGEBULLET = (4 * _root.SCALE);
MAXCELLDISTTODODGEBULLET = ((MAXTIMETODODGEBULLET * _root.BULLETSPEED) / 50);
MAXCELLDISTTODODGEFRAGBOMB = 5;
MAXTIMETODODGEFRAGBOMBFRAGMENT = 50;
MAXDISTTODODGEFRAGBOMBFRAGMENT = (3 * _root.SCALE);
MAXCELLDISTTODODGEFRAGBOMBFRAGMENT = ((MAXTIMETODODGEFRAGBOMBFRAGMENT * (_root.FRAGSPEED + 4)) / 50);
MAXTIMETODODGEGATLINGBULLET = 75;
MAXDISTTODODGEGATLINGBULLET = (3 * _root.SCALE);
MAXCELLDISTTODODGEGATLINGBULLET = ((MAXTIMETODODGEGATLINGBULLET * _root.GATLINGSPEED) / 50);
MAXCELLDISTTODODGELASER = 2;
MAXCELLDISTTOGOFORCRATE = 10;
var goalId = 1;
