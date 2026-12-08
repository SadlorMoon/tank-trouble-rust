// Source: 4399_TankTroublev40.swf | DefineSprite 'laser' (cid=226, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
var linePoints = new Array();
var bounces = 0;
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (active) {
        j = 0;
    L_00046:
        if ((j < _root.LASERHITCHECKINTERVALS)) {
            previousX = x;
            previousY = y;
            x = (x + xSpeed);
            y = (y + ySpeed);
            if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
                bounces = (bounces + 1);
                x = previousX;
                y = previousY;
                x = (x - xSpeed);
                y = (y + ySpeed);
                if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
                    hitOnXInvert = true;
                } else {
                    hitOnXInvert = false;
                }
                x = previousX;
                y = previousY;
                x = (x + xSpeed);
                y = (y - ySpeed);
                if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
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
            if ((deadly > 0)) {
                deadly = (deadly - 1);
            }
            if (((deadly == 0) && ((_root.MASTER == undefined) || _root.MASTER))) {
                _reg3 = 0;
            L_00740:
                if ((_reg3 < _root.TANKS)) {
                    if ((_root.game[("tank" + _reg3)].alive && hitCheck(_root.game[("tank" + _reg3)], {x: x, y: y}))) {
                        if (((_root.game[("tank" + _reg3)].username == _root.AIName) && (bounces == 0))) {
                            if (_root.loginInfo.actualRankedPlayers[0]) {
                                _root.unlockAchievement(36, _root.loginInfo.p1n, _root.loginInfo.k);
                            }
                        }
                        _root.registerHit(owner, _root.game[("tank" + _reg3)]);
                        _root.destroyTank(_reg3);
                        if (_root.MASTER) {
                            _root.sendKillToSlaves("laser", id, owner.username, _reg3);
                            _root.sendKillToServer("laser", owner.username, _root.game[("tank" + _reg3)].username);
                        }
                        j = _root.LASERHITCHECKINTERVALS;
                        lifetime = 1;
                    }
                    _reg3 = (_reg3 + 1);
                    goto L_00740;
                }
            }
            linePoints.push({x: x, y: y});
            j = (j + 1);
            goto L_00046;
        }
    } else {
        j = 0;
    L_01262:
        if ((j < _root.LASERHITCHECKINTERVALS)) {
            linePoints.shift();
            j = (j + 1);
            goto L_01262;
        }
        if ((linePoints.length == 0)) {
            this.removeMovieClip();
        }
    }
    clear();
    lineStyle((3 * (_root.SCALE / 50)), 0, 30);
    moveTo(linePoints[0].x, linePoints[0].y);
    _reg3 = 1;
L_01509:
    if ((_reg3 < linePoints.length)) {
        lineTo(linePoints[_reg3].x, linePoints[_reg3].y);
        _reg3 = (_reg3 + 1);
        goto L_01509;
    }
    lineStyle((2 * (_root.SCALE / 50)), laserColor, 100);
    moveTo(linePoints[0].x, linePoints[0].y);
    _reg3 = 1;
L_01715:
    if ((_reg3 < linePoints.length)) {
        lineTo(linePoints[_reg3].x, linePoints[_reg3].y);
        _reg3 = (_reg3 + 1);
        goto L_01715;
    }
    lifetime = (lifetime - 1);
    if ((lifetime == 0)) {
        owner.laserReady = true;
        active = false;
        _root.setWeapon(owner, "bullet");
    }
};
