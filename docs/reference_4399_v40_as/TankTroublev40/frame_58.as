// Source: 4399_TankTroublev40.swf (SHA-256: beb18e24794449ac...)
// Main Timeline Frame 58

function sendPingResultToServer(id) {
    _reg2 = new XML();
    _reg1 = new XMLNode(1, "message");
    _reg1.attributes.type = "result";
    _reg1.attributes.id = id;
    _reg2.appendChild(_reg1);
    _reg4 = new XMLNode(1, "message");
    _reg4.appendChild(new XMLNode(3, "OK"));
    _reg1.appendChild(_reg4);
    _reg3 = new XMLNode(1, "result");
    _reg3.appendChild(new XMLNode(3, "true"));
    _reg1.appendChild(_reg3);
    connection.send(_reg2);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg2));
    }
}
function doCountdown() {
    if ((_root.countdownValue > 0)) {
        _reg3 = new XML();
        _reg2 = new XMLNode(1, "message");
        _reg2.attributes.type = "updateslaves";
        _reg6 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
        _reg2.attributes.id = _reg6;
        _reg3.appendChild(_reg2);
        _reg4 = new XMLNode(1, "data");
        _reg2.appendChild(_reg4);
        _reg7 = new XMLNode(1, "counter");
        _reg7.appendChild(new XMLNode(3, _root.countdownValue));
        _reg5 = new XMLNode(3, ("countdown:" + Base64.Encode(_reg7.toString())));
        _reg4.appendChild(_reg5);
        connection.send(_reg3);
        if (VERBOSE) {
            trace(("Sending XML: " + _reg3));
        }
        _root.countdownValue = (_root.countdownValue - 1);
    } else {
        if ((_root.countdownValue == 0)) {
            _reg3 = new XML();
            _reg2 = new XMLNode(1, "message");
            _reg2.attributes.type = "updateslaves";
            _reg6 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
            _reg2.attributes.id = _reg6;
            _reg3.appendChild(_reg2);
            _reg4 = new XMLNode(1, "data");
            _reg2.appendChild(_reg4);
            _reg8 = new XMLNode(1, "dummy");
            _reg5 = new XMLNode(3, ("roundstarted:" + Base64.Encode(_reg8.toString())));
            _reg4.appendChild(_reg5);
            connection.send(_reg3);
            if (VERBOSE) {
                trace(("Sending XML: " + _reg3));
            }
            clearInterval(_root.countdownId);
        }
    }
}
function sendRoundStartedToServer() {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "roundstarted";
    _reg4 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg4;
    _reg3.appendChild(_reg2);
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function sendPlayerUpdateToSlaves() {
    _reg7 = new XML();
    _reg5 = new XMLNode(1, "message");
    _reg5.attributes.type = "updateslaves";
    _reg9 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg5.attributes.id = _reg9;
    _reg7.appendChild(_reg5);
    _reg8 = new XMLNode(1, "data");
    _reg5.appendChild(_reg8);
    _reg3 = new XMLNode(1, "tanks");
    _reg4 = 0;
    /* for-in enumerate */ __enum = PLAYERS;
    /* expr */ null;
L_00258:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg6 = _reg0;
        _reg2 = new XMLNode(1, "tank");
        _reg2.attributes.x = PLAYERS[_reg6].tank.x;
        _reg2.attributes.y = PLAYERS[_reg6].tank.y;
        _reg2.attributes.rot = PLAYERS[_reg6].tank._rotation;
        _reg2.attributes.turnLeft = PLAYERS[_reg6].turnLeft;
        _reg2.attributes.forward = PLAYERS[_reg6].forward;
        _reg2.attributes.turnRight = PLAYERS[_reg6].turnRight;
        _reg2.attributes.backup = PLAYERS[_reg6].backup;
        _reg2.attributes.fire = PLAYERS[_reg6].fire;
        _reg2.attributes.id = _reg6;
        _reg3.appendChild(_reg2);
        _reg4 = (_reg4 + 1);
        goto L_00258;
    }
    _reg10 = new XMLNode(3, ("playerupdate:" + Base64.Encode(_reg3.toString())));
    _reg8.appendChild(_reg10);
    connection.send(_reg7);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg7));
    }
}
function sendPlayerUpdateToMaster() {
    _reg4 = new XML();
    _reg3 = new XMLNode(1, "message");
    _reg3.attributes.type = "updatemaster";
    _reg7 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg3.attributes.id = _reg7;
    _reg4.appendChild(_reg3);
    _reg5 = new XMLNode(1, "data");
    _reg3.appendChild(_reg5);
    _reg2 = new XMLNode(1, "tank");
    _reg2.attributes.x = PLAYERS[_root.MYID].tank.x;
    _reg2.attributes.y = PLAYERS[_root.MYID].tank.y;
    _reg2.attributes.rot = PLAYERS[_root.MYID].tank._rotation;
    _reg2.attributes.turnLeft = PLAYERS[_root.MYID].turnLeft;
    _reg2.attributes.forward = PLAYERS[_root.MYID].forward;
    _reg2.attributes.turnRight = PLAYERS[_root.MYID].turnRight;
    _reg2.attributes.backup = PLAYERS[_root.MYID].backup;
    _reg2.attributes.fire = PLAYERS[_root.MYID].fire;
    _reg2.attributes.id = _root.MYID;
    _reg6 = new XMLNode(3, ("playerupdate:" + Base64.Encode(_reg2.toString())));
    _reg5.appendChild(_reg6);
    connection.send(_reg4);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg4));
    }
}
function updateMasterPlayer(playerXML) {
    _reg3 = new Object();
    _reg4 = new Object();
    _reg2 = playerXML.firstChild;
    _reg3 = {x: parseFloat(_reg2.attributes.x), y: parseFloat(_reg2.attributes.y), rot: parseFloat(_reg2.attributes.rot)};
    _reg4 = {turnLeft: _reg2.attributes.turnLeft, forward: _reg2.attributes.forward, turnRight: _reg2.attributes.turnRight, backup: _reg2.attributes.backup, fire: _reg2.attributes.fire};
    _reg5 = _reg2.attributes.id;
    if ((_reg5 != _root.MYID)) {
        updatePlayer(_reg5, _reg3, _reg4);
    }
}
function updateSlavePlayer(playerXML) {
    _reg6 = new Array();
    _reg5 = new Array();
    _reg4 = new Array();
    _reg2 = playerXML.firstChild;
    _reg3 = 0;
L_00090:
    if ((_reg3 < _reg2.childNodes.length)) {
        _reg6[_reg3] = {x: parseFloat(_reg2.childNodes[_reg3].attributes.x), y: parseFloat(_reg2.childNodes[_reg3].attributes.y), rot: parseFloat(_reg2.childNodes[_reg3].attributes.rot)};
        _reg5[_reg3] = {turnLeft: _reg2.childNodes[_reg3].attributes.turnLeft, forward: _reg2.childNodes[_reg3].attributes.forward, turnRight: _reg2.childNodes[_reg3].attributes.turnRight, backup: _reg2.childNodes[_reg3].attributes.backup, fire: _reg2.childNodes[_reg3].attributes.fire};
        _reg4[_reg3] = _reg2.childNodes[_reg3].attributes.id;
        _reg3 = (_reg3 + 1);
        goto L_00090;
    }
    _reg3 = 0;
L_00462:
    if ((_reg3 < _reg4.length)) {
        if ((_reg4[_reg3] != _root.MYID)) {
            updatePlayer(_reg4[_reg3], _reg6[_reg3], _reg5[_reg3]);
        }
        _reg3 = (_reg3 + 1);
        goto L_00462;
    }
}
function sendBulletUpdateToSlaves(bullets) {
    _reg7 = new XML();
    _reg6 = new XMLNode(1, "message");
    _reg6.attributes.type = "updateslaves";
    _reg9 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg6.attributes.id = _reg9;
    _reg7.appendChild(_reg6);
    _reg8 = new XMLNode(1, "data");
    _reg6.appendChild(_reg8);
    _reg5 = new XMLNode(1, "bullets");
    _reg2 = 0;
L_00251:
    if ((_reg2 < bullets.length)) {
        _reg3 = new XMLNode(1, "bullet");
        _reg3.attributes.x = bullets[_reg2].x;
        _reg3.attributes.y = bullets[_reg2].y;
        _reg3.attributes.xSpeed = bullets[_reg2].xSpeed;
        _reg3.attributes.ySpeed = bullets[_reg2].ySpeed;
        _reg3.attributes.id = bullets[_reg2].id;
        _reg3.attributes.lifetime = bullets[_reg2].lifetime;
        _reg5.appendChild(_reg3);
        _reg2 = (_reg2 + 1);
        goto L_00251;
    }
    _reg10 = new XMLNode(3, ("bulletupdate:" + Base64.Encode(_reg5.toString())));
    _reg8.appendChild(_reg10);
    connection.send(_reg7);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg7));
    }
}
function updateSlaveBullets(bulletXML) {
    _reg4 = new Array();
    _reg5 = bulletXML.firstChild;
    _reg2 = 0;
L_00050:
    if ((_reg2 < _reg5.childNodes.length)) {
        _reg4[_reg2] = {x: parseFloat(_reg5.childNodes[_reg2].attributes.x), y: parseFloat(_reg5.childNodes[_reg2].attributes.y), xSpeed: parseFloat(_reg5.childNodes[_reg2].attributes.xSpeed), ySpeed: parseFloat(_reg5.childNodes[_reg2].attributes.ySpeed), id: _reg5.childNodes[_reg2].attributes.id, lifetime: parseInt(_reg5.childNodes[_reg2].attributes.lifetime)};
        _reg2 = (_reg2 + 1);
        goto L_00050;
    }
    _reg2 = 0;
L_00343:
    if ((_reg2 < _reg4.length)) {
        _reg6 = false;
        /* for-in enumerate */ __enum = _root.game;
        /* expr */ null;
    L_00379:
        _reg0 = undefined;
        if ((0 != null)) {
            _reg11 = _reg0;
            if ((_reg11.indexOf("bullet") == 0)) {
                _reg3 = _root.game[_reg11];
                if ((_reg3.id != _reg4[_reg2].id)) goto L_00595;
                _reg3.x = _reg4[_reg2].x;
                _reg3.y = _reg4[_reg2].y;
                _reg3.xSpeed = _reg4[_reg2].xSpeed;
                _reg3.ySpeed = _reg4[_reg2].ySpeed;
                _reg3.lifetime = _reg4[_reg2].lifetime;
                _reg6 = true;
            } else {
                goto L_00379;
            }
        L_00600:
            if ((0 != null)) goto L_00600;
        }
        if (!(_reg6)) {
            unsynchedSlaveBullets.push(_reg4[_reg2]);
        }
        _reg2 = (_reg2 + 1);
        goto L_00343;
    }
}
function sendKillToSlaves(weapon, id, killer, victim) {
    _reg4 = new XML();
    _reg3 = new XMLNode(1, "message");
    _reg3.attributes.type = "updateslaves";
    _reg7 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg3.attributes.id = _reg7;
    _reg4.appendChild(_reg3);
    _reg5 = new XMLNode(1, "data");
    _reg3.appendChild(_reg5);
    _reg2 = new XMLNode(1, "kill");
    _reg2.attributes.weapon = weapon;
    _reg2.attributes.id = id;
    _reg2.attributes.killer = killer;
    _reg2.attributes.victim = victim;
    _reg6 = new XMLNode(3, ("kill:" + Base64.Encode(_reg2.toString())));
    _reg5.appendChild(_reg6);
    connection.send(_reg4);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg4));
    }
}
function sendKillToServer(weapon, killer, victim) {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "addkill";
    _reg6 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg6;
    _reg3.appendChild(_reg2);
    _reg4 = new XMLNode(1, "killerplayerid");
    _reg2.appendChild(_reg4);
    _reg4.appendChild(new XMLNode(3, killer));
    _reg5 = new XMLNode(1, "victimplayerid");
    _reg2.appendChild(_reg5);
    _reg5.appendChild(new XMLNode(3, victim));
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function spawnCrate(pos, rot, weapon) {
    if ((_root.settingsActiveWeapons.length == 0)) {
        return;
    }
    _root.numberOfCrates = (_root.numberOfCrates + 1);
    if (_root.soundOn) {
        _root.soundCrate.start();
    }
    _reg4 = _root.game.mazebg.attachMovie("crate", ((("crate" + _root.reachable[pos].x) + "-") + _root.reachable[pos].y), _root.game.mazebg.getNextHighestDepth());
    _reg4._x = ((_root.reachable[pos].x + 0.5) * _root.SCALE);
    _reg4._y = ((_root.reachable[pos].y + 0.5) * _root.SCALE);
    _reg4.targetScale = (_root.SCALE * 1.5);
    _reg4._rotation = rot;
    _reg4._xscale = 0;
    _reg4._yscale = 0;
    _reg4.scaleSpeed = (_root.SCALE / 5);
    _reg4.scaleSpeedDiff = (_root.SCALE / 20);
    _reg4.landed = false;
    _reg4.id = ((("crate" + _root.reachable[pos].x) + "-") + _root.reachable[pos].y);
    _reg3 = 0;
L_00491:
    if ((_reg3 < _root.NUMBEROFPUFFCLOUDS)) {
        _root.game.mazebg.createEmptyMovieClip(((("puff" + _root.numberOfCrates) + "-") + _reg3), _root.game.mazebg.getNextHighestDepth());
        s = _root.game.mazebg[((("puff" + _root.numberOfCrates) + "-") + _reg3)];
        s.lineStyle((15 * (_root.SCALE / 50)), (8947848 + (Math.random() * 16777215)), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_reg4._x + (s.xspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s.y = ((_reg4._y + (s.yspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (8 - (Math.random() * 5)));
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
        goto L_00491;
    }
    _reg4.gotoAndStop(_root.settingsActiveWeapons[weapon]);
    _reg4.weapon = _root.settingsActiveWeapons[weapon];
    _reg4.pos = pos;
    _root.reachable[pos].used = true;
}
function sendCrateSpawnToSlaves(pos, rot, weapon) {
    _reg4 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "updateslaves";
    _reg7 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg7;
    _reg4.appendChild(_reg2);
    _reg5 = new XMLNode(1, "data");
    _reg2.appendChild(_reg5);
    _reg3 = new XMLNode(1, "crate");
    _reg3.attributes.pos = pos;
    _reg3.attributes.rot = rot;
    _reg3.attributes.weapon = weapon;
    _reg6 = new XMLNode(3, ("crate:" + Base64.Encode(_reg3.toString())));
    _reg5.appendChild(_reg6);
    connection.send(_reg4);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg4));
    }
}
function spawnSlaveCrate(crateXML) {
    _reg1 = crateXML.firstChild;
    spawnCrate(parseInt(_reg1.attributes.pos), parseInt(_reg1.attributes.rot), parseInt(_reg1.attributes.weapon));
}
function sendWeaponToSlaves(weapon, id, player) {
    _reg4 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "updateslaves";
    _reg7 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg7;
    _reg4.appendChild(_reg2);
    _reg5 = new XMLNode(1, "data");
    _reg2.appendChild(_reg5);
    _reg3 = new XMLNode(1, "weapon");
    _reg3.attributes.weapon = weapon;
    _reg3.attributes.id = id;
    _reg3.attributes.player = player;
    _reg6 = new XMLNode(3, ("weapon:" + Base64.Encode(_reg3.toString())));
    _reg5.appendChild(_reg6);
    connection.send(_reg4);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg4));
    }
}
function setSlaveWeapon(weaponXML) {
    _reg3 = weaponXML.firstChild;
    owner = _root.game[("tank" + parseInt(_reg3.attributes.player))];
    if (_root.soundOn) {
        _root.soundClick.start();
    }
    setWeapon(owner, _reg3.attributes.weapon);
    /* for-in enumerate */ __enum = _root.game.mazebg;
    /* expr */ null;
L_00138:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg4 = _reg0;
        if ((_reg4.indexOf("crate") == 0)) {
            _reg2 = _root.game.mazebg[_reg4];
            if ((_reg2.id == _reg3.attributes.id)) {
                _reg2.removeMovieClip();
            }
        }
        goto L_00138;
    }
}
function killPlayer(killXML) {
    _reg5 = killXML.firstChild;
    _reg0 = _reg5.attributes.weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00341;
    } else {
        /* for-in enumerate */ __enum = _root.game;
        /* expr */ null;
    L_00069:
        _reg0 = undefined;
        if ((0 != null)) {
            _reg6 = _reg0;
            if ((_reg6.indexOf("bullet") == 0)) {
                _reg3 = _root.game[_reg6];
                if ((_reg3.id == _reg5.attributes.id)) {
                    _reg3.removeMovieClip();
                }
                goto L_00069;
            }
            if ((_reg6.indexOf("tank") == 0)) {
                _reg4 = _root.game[_reg6];
                if ((_reg4.username == _reg5.attributes.killer)) {
                    _reg4.bulletsFired = (_reg4.bulletsFired - 1);
                }
            }
            goto L_00069;
        }
        destroyTank(parseInt(_reg5.attributes.victim));
        goto L_00516;
        /* for-in enumerate */ __enum = _root.game;
        /* expr */ null;
    L_00350:
        _reg0 = undefined;
        if ((0 != null)) {
            _reg6 = _reg0;
            if ((_reg6.indexOf("laser") == 0)) {
                _reg2 = _root.game[_reg6];
                if ((_reg2.id == _reg5.attributes.id)) {
                    _reg2.lifetime = 1;
                }
            }
            goto L_00350;
        }
        destroyTank(parseInt(_reg5.attributes.victim));
    }
}
function sendRoundEndedToSlaves(winner) {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "updateslaves";
    _reg7 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg7;
    _reg3.appendChild(_reg2);
    _reg5 = new XMLNode(1, "data");
    _reg2.appendChild(_reg5);
    _reg4 = new XMLNode(1, "winnerplayerid");
    _reg4.appendChild(new XMLNode(3, winner));
    _reg6 = new XMLNode(3, ("roundended:" + Base64.Encode(_reg4.toString())));
    _reg5.appendChild(_reg6);
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function sendRoundEndedToServer(winner, experience) {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "roundended";
    _reg6 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg6;
    _reg3.appendChild(_reg2);
    _reg5 = new XMLNode(1, "winnerplayerid");
    _reg5.appendChild(new XMLNode(3, winner));
    _reg2.appendChild(_reg5);
    _reg4 = new XMLNode(1, "winnerexperience");
    _reg4.appendChild(new XMLNode(3, String(experience)));
    _reg2.appendChild(_reg4);
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function sendLeaveGameToServer() {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "leavegame";
    _reg4 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg4;
    _reg3.appendChild(_reg2);
    UNANSWEREDREQUESTS[_reg4] = "leavegame";
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function cleanUpRound() {
    _root.game.removeMovieClip();
    _root.scopeCross.removeMovieClip();
    _root.scopeCircle.removeMovieClip();
    unsynchedSlaveBullets = new Array();
    oldBulletSpeeds = new Object();
}
function sendCleanUpRoundToSlaves() {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "updateslaves";
    _reg6 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg6;
    _reg3.appendChild(_reg2);
    _reg4 = new XMLNode(1, "data");
    _reg2.appendChild(_reg4);
    _reg7 = new XMLNode(1, "dummy");
    _reg5 = new XMLNode(3, ("cleanup:" + Base64.Encode(_reg7.toString())));
    _reg4.appendChild(_reg5);
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
}
function insertWaitingIcon(messageLabel) {
    _reg3 = _root.attachMovie("multiplayerInfo", "waitingIcon", _root.getNextHighestDepth());
    _reg3.gotoAndStop(messageLabel);
    _reg3._x = (((Stage.width / 2) - (_reg3._width / 2)) + 20);
    _reg3._y = (Stage.height / 2);
    _reg3._alpha = -30;
    _reg3.remove = false;
    _reg3.balls._rotation = 0;
    _reg3.onEnterFrame = function() {
        this.balls._rotation = (this.balls._rotation + 4);
        if (this.remove) {
            this._alpha = (this._alpha - 10);
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
    };
}
function removeWaitingIcon() {
    _root.waitingIcon.remove = true;
}
function insertChatPanel() {
    _reg2 = _root.attachMovie("chatPanel", "chatPanel", _root.getNextHighestDepth());
    _reg2._x = (Stage.width / 2);
    _reg2._y = (Stage.height / 2);
    _reg2.initialScale = _reg2._xscale;
    _reg2.targetScale = _reg2._xscale;
    _reg2._xscale = 0;
    _reg2._yscale = 0;
}
function removeChatPanel() {
    _root.chatPanel.remove = true;
}
function insertRandomGamePanel() {
    _reg2 = _root.attachMovie("randomGamePanel", "randomGamePanel", _root.getNextHighestDepth());
    _reg2._x = (356 - ((NUMBEROFGAMES * GAMEPREVIEWWIDTH) / 2));
    _reg2._y = 160;
    _reg2.buttonIndex = 1;
    _reg2.button.gotoAndStop(_reg2.buttonIndex);
    _reg2.initialScale = _reg2._xscale;
    _reg2.targetScale = _reg2._xscale;
    _reg2._xscale = 0;
    _reg2._yscale = 0;
}
function removeRandomGamePanel() {
    _root.randomGamePanel.remove = true;
}
function insertCreateGamePanel() {
    _reg2 = _root.attachMovie("newGamePanel", "newGamePanel", _root.getNextHighestDepth());
    _reg2._x = (Stage.width * 0.5);
    _reg2._y = 336;
    _reg2.button.gotoAndStop(1);
    _reg2.initialScale = _reg2._xscale;
    _reg2.targetScale = _reg2._xscale;
    _reg2._xscale = 0;
    _reg2._yscale = 0;
}
function removeCreateGamePanel() {
    _root.newGamePanel.remove = true;
}
function insertVariousUI() {
    selectGameHeadline = _root.attachMovie("selectGame", "selectGame", _root.getNextHighestDepth());
    selectGameHeadline.swapDepths(0);
    selectGameHeadline._x = 356;
    selectGameHeadline._y = 68;
    flagAndTextLine = _root.attachMovie("flagAndTextPanel", "flagAndTextPanel", _root.getNextHighestDepth());
    flagAndTextLine._x = (Stage.width * 0.5);
    flagAndTextLine._y = 475;
    flagAndTextLine.flag.gotoAndStop(_root.SELECTEDCOUNTRY);
    flagAndTextLine.message.text = (((((("You are connected to " + _root.SELECTEDCOUNTRY) + " (") + _root.CURRENTGAMESONSERVER) + " game") + ((_root.CURRENTGAMESONSERVER != 1) ? "s" : "")) + ")");
    _reg3 = _root.PINGS[_root.SELECTEDHOST];
    _reg2 = (_reg3.pingIn - _reg3.pingOut);
    if ((_reg2 < 40)) {
        flagAndTextLine.latency.gotoAndStop(1);
    } else {
        if ((_reg2 < 100)) {
            flagAndTextLine.latency.gotoAndStop(2);
        } else {
            if ((_reg2 < 200)) {
                flagAndTextLine.latency.gotoAndStop(3);
            } else {
                flagAndTextLine.latency.gotoAndStop(4);
            }
        }
    }
}
function removeVariousUI() {
    _root.selectGame.removeMovieClip();
    _root.flagAndTextPanel.removeMovieClip();
}
function insertCountdownPanel(counterValue) {
    _reg2 = _root.attachMovie("countdownPanel", ("countdownPanel" + counterValue), _root.getNextHighestDepth());
    _reg2._x = (Stage.width * 0.5);
    _reg2._y = (Stage.height * 0.5);
    _reg2._xscale = 100;
    _reg2._yscale = 100;
    _reg2.background.gotoAndStop((random(3) + 1));
    _reg2.countdownText.text = counterValue;
}
function getGameWithId(id) {
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00006:
    _reg0 = undefined;
    if ((0 != null)) {
        $game = _reg0;
        if ((_root[$game]._name.substr(0, 4) == "game")) {
            if ((_root[$game].gameId == id)) {
                if ((0 != null)) goto L_00107;
                return _root[$game];
            }
        }
        goto L_00006;
    }
    return null;
}
function checkForId(id, states) {
    _reg1 = 0;
L_00017:
    if ((_reg1 < states.length)) {
        if ((id == states[_reg1].firstChild.firstChild.nodeValue)) {
            return true;
        }
        _reg1 = (_reg1 + 1);
        goto L_00017;
    }
    return false;
}
function insertGamePanel(num, gameState, randomPanelVisible) {
    _reg2 = _root.attachMovie("gamePanel", ("game" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg2._x = ((356 - (((NUMBEROFGAMES - (!(randomPanelVisible) ? 1 : 0)) * GAMEPREVIEWWIDTH) / 2)) + (num * GAMEPREVIEWWIDTH));
    _reg2._y = 160;
    _reg2.gameId = gameState.firstChild.firstChild.nodeValue;
    _reg2.buttonIndex = 1;
    _reg2.button.gotoAndStop(_reg2.buttonIndex);
    _reg2.tank0._visible = false;
    _reg2.tank1._visible = false;
    _reg2.tank2._visible = false;
    _reg2.tank3._visible = false;
    _reg2.lock._visible = false;
    _reg2.help._visible = false;
    _reg2.initialScale = _reg2._xscale;
    _reg2.targetScale = _reg2._xscale;
    _reg2._xscale = 0;
    _reg2._yscale = 0;
    _reg2.initialGameState = gameState;
}
function removeGamePanels() {
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00006:
    _reg0 = undefined;
    if ((0 != null)) {
        $game = _reg0;
        if ((_root[$game]._name.substr(0, 4) == "game")) {
            _root[$game].remove = true;
            _root[$game] = null;
        }
        goto L_00006;
    }
    _root.newGamePanel.remove = true;
    _root.randomGamePanel.remove = true;
}
function updateGamePanels(node, randomPanelVisible) {
    _reg4 = (!(node.hasChildNodes()) ? new Array() : node.childNodes);
    NUMBEROFGAMES = Math.min(_reg4.length, 3);
    _reg2 = 0;
L_00105:
    if ((_reg2 < _reg4.length)) {
        trace(((_reg2 + ": ") + _reg4[_reg2].firstChild.firstChild.nodeValue));
        _reg3 = getGameWithId(_reg4[_reg2].firstChild.firstChild.nodeValue);
        if (((_reg3 != null) && (_reg3.targetScale != 0))) {
            _reg3.initialX = ((356 - (((NUMBEROFGAMES - (!(randomPanelVisible) ? 1 : 0)) * GAMEPREVIEWWIDTH) / 2)) + ((_reg2 + (!(randomPanelVisible) ? 0 : 1)) * GAMEPREVIEWWIDTH));
            _reg3.initialY = 160;
            _reg3.updateInfo(_reg4[_reg2]);
        } else {
            if (((_reg2 < NUMBEROFGAMES) && ((_reg3 == null) || (_reg3.targetScale != 0)))) {
                insertGamePanel((_reg2 + (!(randomPanelVisible) ? 0 : 1)), _reg4[_reg2], randomPanelVisible);
            }
        }
        _reg2 = (_reg2 + 1);
        goto L_00105;
    }
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00540:
    _reg0 = undefined;
    if ((0 != null)) {
        $game = _reg0;
        if ((_root[$game]._name.substr(0, 4) == "game")) {
            if (!(checkForId(_root[$game].gameId, _reg4))) {
                _root[$game].remove = true;
                _root[$game] = null;
            }
        }
        goto L_00540;
    }
    _root.randomGamePanel.initialX = (356 - ((NUMBEROFGAMES * GAMEPREVIEWWIDTH) / 2));
}
function getScoreboardWithId(id) {
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00006:
    _reg0 = undefined;
    if ((0 != null)) {
        $scoreboard = _reg0;
        if ((_root[$scoreboard]._name.substr(0, 10) == "scoreboard")) {
            if ((_root[$scoreboard].playerId == id)) {
                if ((0 != null)) goto L_00107;
                return _root[$scoreboard];
            }
        }
        goto L_00006;
    }
    return null;
}
function createScoreboard(num, playerState) {
    _reg2 = _root.attachMovie("scoreboardPanel", ("scoreboard" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg2.scoreboard.score.text = _reg2.scoreboard.score.text;
    _reg3 = 70.8;
    _reg2.scoreboard.score.autoSize = "left";
    _reg2.scoreboard.score._x = ((_reg3 / 2) - 5);
    _reg2._x = 0;
    _reg2._y = 0;
    _reg2.scoreboard._x = (((MOVIEWIDTH / 2) - (((NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH) / 2)) + (num * SCOREBOARDWIDTH));
    _reg2.scoreboard._y = (MOVIEHEIGHT - 25);
    _reg2.scoreboard._xscale = 0;
    _reg2.scoreboard._yscale = 0;
    _reg2.desiredX = _reg2.scoreboard._x;
    _reg2.desiredY = _reg2.scoreboard._y;
    _reg2.x = _reg2.scoreboard._x;
    _reg2.y = _reg2.scoreboard._y;
    _reg2.playerId = playerState.childNodes[0].firstChild.nodeValue;
    PLAYERS[_reg2.playerId].scoreboardPanel = _reg2;
    _reg2.initialPlayerState = playerState;
    _reg2.targetScale = 100;
    _reg2.scaleSpeed = 0;
    _reg2.removeCount = 5;
    return _reg2;
}
function removeScoreboards() {
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00006:
    _reg0 = undefined;
    if ((0 != null)) {
        $scoreboard = _reg0;
        if ((_root[$scoreboard]._name.substr(0, 10) == "scoreboard")) {
            _root[$scoreboard].targetScale = 0;
            _root[$scoreboard] = null;
        }
        goto L_00006;
    }
}
function updateScoreboards(activeNode, queuedNode) {
    _reg5 = (!(activeNode.hasChildNodes()) ? new Array() : activeNode.childNodes);
    _reg4 = (!(queuedNode.hasChildNodes()) ? new Array() : queuedNode.childNodes);
    NUMBEROFSCOREBOARDS = (_reg5.length + _reg4.length);
    _reg6 = 0;
    _reg3 = 0;
L_00164:
    if ((_reg3 < _reg5.length)) {
        trace(((("Active " + _reg3) + ": ") + _reg5[_reg3].firstChild.firstChild.nodeValue));
        _reg2 = getScoreboardWithId(_reg5[_reg3].firstChild.firstChild.nodeValue);
        if (((_reg2 != null) && (_reg2.targetScale != 0))) {
            _reg2.desiredX = (((MOVIEWIDTH / 2) - (((NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH) / 2)) + (_reg6 * SCOREBOARDWIDTH));
            _reg2.updateInfo(_reg5[_reg3]);
        } else {
            createScoreboard(_reg6, _reg5[_reg3]);
        }
        _reg6 = (_reg6 + 1);
        _reg3 = (_reg3 + 1);
        goto L_00164;
    }
    _reg3 = 0;
L_00464:
    if ((_reg3 < _reg4.length)) {
        trace(((("Queued " + _reg3) + ": ") + _reg4[_reg3].firstChild.firstChild.nodeValue));
        _reg2 = getScoreboardWithId(_reg4[_reg3].firstChild.firstChild.nodeValue);
        if (((_reg2 != null) && (_reg2.targetScale != 0))) {
            _reg2.desiredX = (((MOVIEWIDTH / 2) - (((NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH) / 2)) + (_reg6 * SCOREBOARDWIDTH));
            _reg2.updateInfo(_reg4[_reg3]);
        } else {
            newScoreboard = createScoreboard(_reg6, _reg4[_reg3]);
        }
        _reg6 = (_reg6 + 1);
        _reg3 = (_reg3 + 1);
        goto L_00464;
    }
    /* for-in enumerate */ __enum = _root;
    /* expr */ null;
L_00755:
    _reg0 = undefined;
    if ((0 != null)) {
        $scoreboard = _reg0;
        if ((_root[$scoreboard]._name.substr(0, 10) == "scoreboard")) {
            if ((!(checkForId(_root[$scoreboard].playerId, _reg5)) && !(checkForId(_root[$scoreboard].playerId, _reg4)))) {
                _root[$scoreboard].targetScale = 0;
                _root[$scoreboard] = null;
            }
        }
        goto L_00755;
    }
}
function sendMazeToSlaves(maze, tanks) {
    mazeString = "";
    _reg2 = 0;
L_00025:
    if ((_reg2 < maze[0].length)) {
        _reg4 = 0;
    L_00072:
        if ((_reg4 < maze.length)) {
            mazeString = (mazeString + maze[_reg4][_reg2][0]);
            mazeString = (mazeString + maze[_reg4][_reg2][1]);
            mazeString = (mazeString + maze[_reg4][_reg2][2]);
            _reg4 = (_reg4 + 1);
            goto L_00072;
        }
        _reg2 = (_reg2 + 1);
        goto L_00025;
    }
    _reg10 = new XML();
    _reg9 = new XMLNode(1, "message");
    _reg9.attributes.type = "updateslaves";
    _reg13 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg9.attributes.id = _reg13;
    _reg10.appendChild(_reg9);
    _reg11 = new XMLNode(1, "data");
    _reg9.appendChild(_reg11);
    _reg8 = new XMLNode(1, "maze");
    _reg8.attributes.width = maze.length;
    _reg8.attributes.height = maze[0].length;
    _reg8.appendChild(new XMLNode(3, mazeString));
    _reg7 = new XMLNode(1, "tanks");
    _reg4 = 0;
L_00585:
    if ((_reg4 < tanks.length)) {
        _reg5 = new XMLNode(1, "tank");
        _reg5.attributes.x = tanks[_reg4].x;
        _reg5.attributes.y = tanks[_reg4].y;
        _reg5.attributes.rot = tanks[_reg4].rot;
        _reg5.attributes.id = tanks[_reg4].id;
        _reg7.appendChild(_reg5);
        _reg4 = (_reg4 + 1);
        goto L_00585;
    }
    _reg8.appendChild(_reg7);
    _reg12 = new XMLNode(3, ("maze:" + Base64.Encode(_reg8.toString())));
    _reg11.appendChild(_reg12);
    connection.send(_reg10);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg10));
    }
}
function generateMasterMazeAndStartCountdown() {
    _reg2 = new Array(CURRENTACTIVEPLAYERS);
    _root.reachable = new Array();
    maze = setupMasterMaze(_reg2);
    _root.frozen = true;
    sendMazeToSlaves(maze, _reg2);
    setupCommonMaze(maze);
    STATE = 8;
    _root.countdownValue = 3;
    _root.countdownId = setInterval(doCountdown, 500);
}
function setupMasterMaze(tanks) {
    _reg5 = new Array(tanks.length);
    _reg3 = 0;
    /* for-in enumerate */ __enum = PLAYERS;
    /* expr */ null;
L_00048:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg10 = _reg0;
        _reg5[_reg3] = _reg10;
        _reg3 = (_reg3 + 1);
        goto L_00048;
    }
L_00098:
    if ((_root.reachable.length < (2 * CURRENTACTIVEPLAYERS))) {
        WIDTH = (Math.floor(random(9)) + 4);
        HEIGHT = (Math.floor(random(7)) + 4);
        SCALE = Math.min(((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125)), (MOVIEWIDTH / (WIDTH + 0.125)));
        maze = createMaze(WIDTH, HEIGHT);
        tanks[0] = {x: Math.floor((Math.random() * WIDTH)), y: Math.floor((Math.random() * HEIGHT)), rot: (Math.floor((Math.random() * 36)) * 10), id: _reg5[0]};
        _root.reachable = calcReachable(maze, tanks[0].x, tanks[0].y);
        goto L_00098;
    }
    _root.reachable[0].used = true;
    _reg3 = 1;
L_00613:
    if ((_reg3 < CURRENTACTIVEPLAYERS)) {
        _reg4 = Math.floor((Math.random() * _root.reachable.length));
        if ((_root.reachable[_reg4].used != true)) {
            tanks[_reg3] = {x: _root.reachable[_reg4].x, y: _root.reachable[_reg4].y, rot: (Math.floor((Math.random() * 36)) * 10), id: _reg5[_reg3]};
            _root.reachable[_reg4].used = true;
        } else {
            _reg3 = (_reg3 - 1);
        }
        _reg3 = (_reg3 + 1);
        goto L_00613;
    }
    _reg3 = 0;
L_00916:
    if ((_reg3 < _root.reachable.length)) {
        _root.reachable[_reg3].used = false;
        _reg3 = (_reg3 + 1);
        goto L_00916;
    }
    _root.numberOfCrates = 0;
    _root.createEmptyMovieClip("game", 0);
    drawMaze(maze, SCALE);
    _reg3 = 0;
    _reg3 = 0;
L_01077:
    if ((_reg3 < tanks.length)) {
        setupPlayer(_reg3, tanks[_reg3], SCALE);
        _reg3 = (_reg3 + 1);
        goto L_01077;
    }
    return maze;
}
function setupSlaveMaze(mazeNode) {
    _reg12 = mazeNode.attributes.width;
    _reg10 = mazeNode.attributes.height;
    _reg3 = new Array(_reg12);
    _reg8 = 0;
L_00073:
    if ((_reg8 < _reg12)) {
        _reg3[_reg8] = new Array(_reg10);
        _reg4 = 0;
    L_00122:
        if ((_reg4 < _reg10)) {
            _reg3[_reg8][_reg4] = new Array(0, 0, 0);
            _reg4 = (_reg4 + 1);
            goto L_00122;
        }
        _reg8 = (_reg8 + 1);
        goto L_00073;
    }
    _reg7 = mazeNode.firstChild.nodeValue;
    _reg6 = 0;
    _reg5 = 0;
L_00270:
    if ((_reg5 < _reg10)) {
        _reg2 = 0;
    L_00301:
        if ((_reg2 < _reg12)) {
            _reg6 = (_reg6 + 1);
            if ((_reg7.charAt(_reg6) == "1")) {
                _reg3[_reg2][_reg5][0] = 1;
            }
            _reg6 = (_reg6 + 1);
            if ((_reg7.charAt(_reg6) == "1")) {
                _reg3[_reg2][_reg5][1] = 1;
            }
            _reg6 = (_reg6 + 1);
            if ((_reg7.charAt(_reg6) == "1")) {
                _reg3[_reg2][_reg5][2] = 1;
            }
            _reg2 = (_reg2 + 1);
            goto L_00301;
        }
        _reg5 = (_reg5 + 1);
        goto L_00270;
    }
    _reg11 = new Array();
    _reg9 = mazeNode.childNodes[1];
    _reg8 = 0;
L_00608:
    if ((_reg8 < _reg9.childNodes.length)) {
        _reg11[_reg8] = {x: parseInt(_reg9.childNodes[_reg8].attributes.x), y: parseInt(_reg9.childNodes[_reg8].attributes.y), rot: parseFloat(_reg9.childNodes[_reg8].attributes.rot), id: _reg9.childNodes[_reg8].attributes.id};
        _reg8 = (_reg8 + 1);
        goto L_00608;
    }
    _root.reachable = calcReachable(_reg3, _reg11[0].x, _reg11[0].y);
    WIDTH = _reg3.length;
    HEIGHT = _reg3[0].length;
    SCALE = Math.min(((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125)), (MOVIEWIDTH / (WIDTH + 0.125)));
    _root.createEmptyMovieClip("game", 0);
    drawMaze(_reg3, SCALE);
    _reg8 = 0;
L_01042:
    if ((_reg8 < _reg11.length)) {
        setupPlayer(_reg8, _reg11[_reg8], SCALE);
        _reg8 = (_reg8 + 1);
        goto L_01042;
    }
    setupCommonMaze(_reg3);
}
function setupCommonMaze(maze) {
    _reg7 = Math.floor((maze.length * SCALE));
    _reg6 = Math.floor((maze[0].length * SCALE));
    _reg3 = Math.floor((SCALE / 16));
    _reg2 = 1;
    _reg4 = ((_reg7 + (2 * _reg3)) + (2 * _reg2));
    _reg5 = ((_reg6 + (2 * _reg3)) + (2 * _reg2));
    if ((_reg4 > MOVIEWIDTH)) {
        _reg4 = MOVIEWIDTH;
    }
    if ((_reg5 > (MOVIEHEIGHT - HEIGHTTOBOTTOM))) {
        _reg5 = (MOVIEHEIGHT - HEIGHTTOBOTTOM);
    }
    gameX = (((10 + _reg3) + _reg2) + Math.floor(((MOVIEWIDTH / 2) - (_reg4 / 2))));
    gameY = ((10 + _reg3) + _reg2);
    _root.game._x = gameX;
    _root.game._y = gameY;
    _root.TANKS = _root.CURRENTACTIVEPLAYERS;
}
function clearGameState() {
    PLAYERS = new Object();
    _root.CURRENTACTIVEPLAYERS = 0;
}
function setupGameState(doc) {
    _reg3 = (!(doc.firstChild.firstChild.hasChildNodes()) ? new Array() : doc.firstChild.firstChild.childNodes);
    _reg4 = (!(doc.firstChild.childNodes[1].hasChildNodes()) ? new Array() : doc.firstChild.childNodes[1].childNodes);
    _root.CURRENTACTIVEPLAYERS = _reg3.length;
    _reg2 = 0;
L_00206:
    if ((_reg2 < _reg3.length)) {
        setupPlayerState(_reg3[_reg2].childNodes[0].firstChild.nodeValue, _reg3[_reg2].childNodes[1].firstChild.nodeValue, _reg3[_reg2].childNodes[2].firstChild.nodeValue, parseInt(_reg3[_reg2].childNodes[8].firstChild.nodeValue));
        _reg2 = (_reg2 + 1);
        goto L_00206;
    }
    _reg2 = 0;
L_00423:
    if ((_reg2 < _reg4.length)) {
        setupPlayerState(_reg4[_reg2].childNodes[0].firstChild.nodeValue, _reg4[_reg2].childNodes[1].firstChild.nodeValue, _reg4[_reg2].childNodes[2].firstChild.nodeValue, parseInt(_reg4[_reg2].childNodes[8].firstChild.nodeValue));
        _reg2 = (_reg2 + 1);
        goto L_00423;
    }
    updateScoreboards(doc.firstChild.firstChild, doc.firstChild.childNodes[1]);
}
function setupPlayerState(id, turretColor, baseColor, experience) {
    if ((PLAYERS[id] == undefined)) {
        PLAYERS[id] = new Object();
    }
    PLAYERS[id].trac = baseColor;
    PLAYERS[id].turc = turretColor;
    PLAYERS[id].e = experience;
}
function requestAuthenticatedPlayerInfo() {
    _reg5 = new LoadVars();
    _reg5.onLoad = function(success) {
        if (success) {
            this.response = _root.decodeMessage(this.r);
            if ((this.response.token != undefined)) {
                _reg4 = new XML();
                _reg3 = new XMLNode(1, "message");
                _reg3.attributes.type = "authenticate";
                _reg5 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
                _reg3.attributes.id = _reg5;
                _reg4.appendChild(_reg3);
                _reg7 = new XMLNode(1, "username");
                _reg6 = new XMLNode(1, "token");
                _reg7.appendChild(new XMLNode(3, _root.loginInfo.p1n));
                _reg6.appendChild(new XMLNode(3, this.response.token));
                _reg3.appendChild(_reg7);
                _reg3.appendChild(_reg6);
                connection.send(_reg4);
                if (VERBOSE) {
                    trace(("Sending XML: " + _reg4));
                }
                UNANSWEREDREQUESTS[_reg5] = "authenticate";
            } else {
                displayErrorMessage("Server error. Please log out and back in again.");
            }
        } else {
            if (DEBUG) {
                _reg4 = new XML();
                _reg3 = new XMLNode(1, "message");
                _reg3.attributes.type = "authenticate";
                _reg5 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
                _reg3.attributes.id = _reg5;
                _reg4.appendChild(_reg3);
                _reg7 = new XMLNode(1, "username");
                _reg6 = new XMLNode(1, "token");
                _reg7.appendChild(new XMLNode(3, _root.loginInfo.p1n));
                _reg6.appendChild(new XMLNode(3, "LARS"));
                _reg3.appendChild(_reg7);
                _reg3.appendChild(_reg6);
                connection.send(_reg4);
                if (VERBOSE) {
                    trace(("Sending XML: " + _reg4));
                }
                UNANSWEREDREQUESTS[_reg5] = "authenticate";
            } else {
                displayErrorMessage("Server error. Please wait a while and try again.");
            }
        }
    };
    _reg5.load(("includes/getUserAuthentication.php?q=" + Base64.Encode(shuffleMessage(((((("username=" + _root.loginInfo.p1n) + "&a=") + Math.random()) + "&b=") + Math.random())))));
}
function requestGames() {
    _reg3 = new XML();
    _reg2 = new XMLNode(1, "message");
    _reg2.attributes.type = "listgames";
    _reg4 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
    _reg2.attributes.id = _reg4;
    _reg3.appendChild(_reg2);
    connection.send(_reg3);
    if (VERBOSE) {
        trace(("Sending XML: " + _reg3));
    }
    UNANSWEREDREQUESTS[_reg4] = "listgames";
}
function checkJoinResult(status, message) {
    if ((status != 1)) {
        displayErrorMessage(message);
    }
    return (status == 1);
}
function setupPlayer(number, info, scale) {
    _reg2 = _root.game.attachMovie("gameTank", ("tank" + number), _root.game.getNextHighestDepth());
    _reg2._x = (((info.x + 0.5) * scale) + _root.game.mazemc._x);
    _reg2._y = (((info.y + 0.5) * scale) + _root.game.mazemc._y);
    _reg2._rotation = info.rot;
    _reg2._xscale = (0.55 * scale);
    _reg2._yscale = (0.55 * scale);
    _reg2.base.gotoAndStop(1);
    _reg2.turret.gotoAndStop(1);
    _reg5 = -1;
    _reg2.baseColor = parseInt(PLAYERS[info.id].trac);
    _reg2.turretColor = parseInt(PLAYERS[info.id].turc);
    _reg2.username = info.id;
    if ((info.id == _root.MYID)) {
        _reg5 = _root.loginInfo.playerNumToControlNum[0];
        _root.MYTANK = _reg2;
    }
    PLAYERS[info.id].tank = _reg2;
    PLAYERS[info.id].turnLeft = false;
    PLAYERS[info.id].forward = false;
    PLAYERS[info.id].turnRight = false;
    PLAYERS[info.id].backup = false;
    PLAYERS[info.id].fire = false;
    attachNameTag(_reg2, info.id, scale);
    setupControls(_reg2, _reg5);
    _reg2.scoreboard = _root[(("player" + info.id) + "ScoreBoard")];
    _reg6 = new Color(_reg2.base.background);
    _reg6.setRGB(_reg2.baseColor);
    _root.setEquipment(_reg2, "none");
    _root.setWeapon(_reg2, STARTWEAPON);
}
function attachNameTag(tank, id, scale) {
    _reg3 = _root.game.createEmptyMovieClip(("nameTag" + id), _root.game.getNextHighestDepth());
    _reg3.trackTank = tank;
    _reg3.lifetime = 75;
    _reg3.name = _reg3.createTextField("name", _reg3.getNextHighestDepth(), 0, -20, 1, 1);
    _reg3.name.autoSize = "left";
    _reg3.name.text = id;
    _reg4 = new TextFormat();
    _reg4.bold = true;
    _reg4.font = "eurostile";
    _reg4.size = 18;
    _reg4.color = parseInt(PLAYERS[id].trac);
    _reg3.name.embedFonts = true;
    _reg3.name.setTextFormat(_reg4);
    _reg3._x = (_reg3.trackTank._x - (_reg3.name._width / 2));
    _reg3._y = Math.max(10, (_reg3.trackTank._y - (0.55 * scale)));
    _reg5 = _reg3.name.filters;
    _reg5.push(new flash.filters.DropShadowFilter(3, 90, 0, 0.5, 5, 5));
    _reg3.name.filters = _reg5;
    _reg3.onEnterFrame = function() {
        this._x = (this.trackTank._x - (this.name._width / 2));
        this._y = Math.max(10, (this.trackTank._y - (0.55 * scale)));
        this.lifetime = (this.lifetime - 1);
        if ((this.lifetime <= 0)) {
            this._alpha = (this._alpha - 10);
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        }
        if (!(this.trackTank.alive)) {
            this.lifetime = 0;
        }
    };
}
function setupControls(tank, controlNumber) {
    _reg0 = controlNumber;
    if ((_reg0 !== 0)) {
        if ((_reg0 === 1)) goto L_00150;
        if ((_reg0 === 2)) goto L_00236;
    } else {
        tank.KEYTURNLEFT = 83;
        tank.KEYFORWARD = 69;
        tank.KEYTURNRIGHT = 70;
        tank.KEYBACKUP = 68;
        tank.KEYFIRE = 81;
        tank.mouseTank = false;
        goto L_00724;
        tank.KEYTURNLEFT = 37;
        tank.KEYFORWARD = 38;
        tank.KEYTURNRIGHT = 39;
        tank.KEYBACKUP = 40;
        tank.KEYFIRE = 77;
        tank.mouseTank = false;
        goto L_00724;
        tank.mouseTank = true;
        Mouse.hide();
        _root.attachMovie("scopeCross", "scopeCross", _root.getNextHighestDepth());
        _root.attachMovie("scopeCircle", "scopeCircle", _root.getNextHighestDepth());
        deltaX = (_root.game.mazemc._xmouse - tank._x);
        deltaY = (_root.game.mazemc._ymouse - tank._y);
        deltaLength = Math.sqrt((Math.pow(deltaX, 2) + Math.pow(deltaY, 2)));
        _root.scopeCross._x = _root._xmouse;
        _root.scopeCross._y = _root._ymouse;
        if ((deltaLength > 60)) {
            _root.scopeCircle._x = ((_root.game._x + tank._x) + ((deltaX / deltaLength) * 60));
            _root.scopeCircle._y = ((_root.game._y + tank._y) + ((deltaY / deltaLength) * 60));
        } else {
            _root.scopeCircle._x = _root._xmouse;
            _root.scopeCircle._y = _root._ymouse;
        }
    }
}
function updatePlayer(id, position, deltas) {
    _reg7 = ((deltas.turnLeft == "true") || (deltas.turnRight == "true"));
    _reg8 = ((deltas.forward == "true") || (deltas.backup == "true"));
    _reg6 = (((PLAYERS[id].tank.x - position.x) * (PLAYERS[id].tank.x - position.x)) + ((PLAYERS[id].tank.y - position.y) * (PLAYERS[id].tank.y - position.y)));
    _reg5 = Math.abs((PLAYERS[id].tank._rotation - position.rot));
    if ((!(_reg8) || (_reg6 > ((25 * (_root.SCALE / 50)) * (_root.SCALE / 50))))) {
        PLAYERS[id].tank.x = position.x;
        PLAYERS[id].tank.y = position.y;
    }
    if ((!(_reg7) || ((_reg5 > 10) && (_reg5 < 350)))) {
        PLAYERS[id].tank._rotation = position.rot;
    }
    PLAYERS[id].turnLeft = (deltas.turnLeft == "true");
    PLAYERS[id].forward = (deltas.forward == "true");
    PLAYERS[id].turnRight = (deltas.turnRight == "true");
    PLAYERS[id].backup = (deltas.backup == "true");
    PLAYERS[id].fire = (deltas.fire == "true");
}
function createMaze(xsize, ysize) {
    tempmaze = new Array((xsize + 1));
    _reg2 = 0;
L_00043:
    if ((_reg2 < tempmaze.length)) {
        tempmaze[_reg2] = new Array((ysize + 1));
        _reg2 = (_reg2 + 1);
        goto L_00043;
    }
    _reg2 = 0;
L_00130:
    if ((_reg2 < tempmaze.length)) {
        _reg1 = 0;
    L_00169:
        if ((_reg1 < tempmaze[_reg2].length)) {
            tempmaze[_reg2][_reg1] = random(4);
            _reg1 = (_reg1 + 1);
            goto L_00169;
        }
        _reg2 = (_reg2 + 1);
        goto L_00130;
    }
    maze = new Array(xsize);
    _reg2 = 0;
L_00287:
    if ((_reg2 < maze.length)) {
        maze[_reg2] = new Array(ysize);
        _reg2 = (_reg2 + 1);
        goto L_00287;
    }
    _reg2 = 0;
L_00363:
    if ((_reg2 < maze.length)) {
        _reg1 = 0;
    L_00401:
        if ((_reg1 < maze[_reg2].length)) {
            _reg3 = ((tempmaze[_reg2][(_reg1 + 1)] == 2) || (tempmaze[(_reg2 + 1)][(_reg1 + 1)] == 0));
            _reg4 = ((tempmaze[_reg2][_reg1] == 1) || (tempmaze[_reg2][(_reg1 + 1)] == 3));
            maze[_reg2][_reg1] = new Array(1, (!(_reg3) ? 0 : 1), (!(_reg4) ? 0 : 1));
            _reg1 = (_reg1 + 1);
            goto L_00401;
        }
        _reg2 = (_reg2 + 1);
        goto L_00363;
    }
    return maze;
}
function calcReachable(maze, startx, starty) {
    _root.reachableIndex = new Array(maze.length);
    _reg6 = 0;
L_00042:
    if ((_reg6 < maze.length)) {
        _root.reachableIndex[_reg6] = new Array(maze[_reg6].length);
        _reg6 = (_reg6 + 1);
        goto L_00042;
    }
    _reg4 = new Array();
    _reg7 = new Array();
    _reg5 = new Array();
    _reg5.push({x: startx, y: starty});
L_00203:
    if ((_reg5.length > 0)) {
        _reg2 = _reg5.pop();
        reachableIndex[_reg2.x][_reg2.y] = _reg7.length;
        _reg7.push(_reg2);
        _reg4[(_reg2.x + (_reg2.y * maze.length))] = true;
        if (((maze[_reg2.x][_reg2.y][2] == 0) && (_reg2.x > 0))) {
            if ((_reg4[((_reg2.x - 1) + (_reg2.y * maze.length))] == undefined)) {
                _reg4[((_reg2.x - 1) + (_reg2.y * maze.length))] = true;
                _reg5.push({x: (_reg2.x - 1), y: _reg2.y});
            }
        }
        if (((maze[(_reg2.x + 1)][_reg2.y][2] == 0) && (_reg2.x < (maze.length - 1)))) {
            if ((_reg4[((_reg2.x + 1) + (_reg2.y * maze.length))] == undefined)) {
                _reg4[((_reg2.x + 1) + (_reg2.y * maze.length))] = true;
                _reg5.push({x: (_reg2.x + 1), y: _reg2.y});
            }
        }
        if (((maze[_reg2.x][(_reg2.y - 1)][1] == 0) && (_reg2.y > 0))) {
            if ((_reg4[(_reg2.x + ((_reg2.y - 1) * maze.length))] == undefined)) {
                _reg4[(_reg2.x + ((_reg2.y - 1) * maze.length))] = true;
                _reg5.push({x: _reg2.x, y: (_reg2.y - 1)});
            }
        }
        if (((maze[_reg2.x][_reg2.y][1] == 0) && (_reg2.y < (maze[_reg2.x].length - 1)))) {
            if ((_reg4[(_reg2.x + ((_reg2.y + 1) * maze.length))] == undefined)) {
                _reg4[(_reg2.x + ((_reg2.y + 1) * maze.length))] = true;
                _reg5.push({x: _reg2.x, y: (_reg2.y + 1)});
            }
        }
        goto L_00203;
    }
    return _reg7;
}
function drawMaze(maze, scale) {
    _root.game.createEmptyMovieClip("mazebg", -1000);
    _root.game.createEmptyMovieClip("mazemc", _root.game.getNextHighestDepth());
    var mazeWidth = Math.floor((maze.length * scale));
    var mazeHeight = Math.floor((maze[0].length * scale));
    var lineThickness = Math.floor((scale / 16));
    var edgeThickness = 1;
    with (_root.game.mazebg) {
        lineStyle(undefined, 0, 100, true, "normal", "square", "square");
        var x = 0;
    L_00053:
        if ((x < maze.length)) {
            var y = 0;
        L_00093:
            if ((y < maze[x].length)) {
                if ((maze[x][y][0] != 0)) {
                    moveTo(((Math.floor((x * scale)) - lineThickness) - edgeThickness), ((Math.floor((y * scale)) - lineThickness) - edgeThickness));
                    beginFill(0, 100);
                    lineTo(((Math.floor(((x + 1) * scale)) + lineThickness) + edgeThickness), ((Math.floor((y * scale)) - lineThickness) - edgeThickness));
                    lineTo(((Math.floor(((x + 1) * scale)) + lineThickness) + edgeThickness), ((Math.floor(((y + 1) * scale)) + lineThickness) + edgeThickness));
                    lineTo(((Math.floor((x * scale)) - lineThickness) - edgeThickness), ((Math.floor(((y + 1) * scale)) + lineThickness) + edgeThickness));
                    endFill();
                }
                y = (y + 1);
                goto L_00093;
            }
            x = (x + 1);
            goto L_00053;
        }
        lineStyle(undefined, 0, 100, true, "normal", "square", "square");
        var x = 0;
    L_00765:
        if ((x < maze.length)) {
            var y = 0;
        L_00805:
            if ((y < maze[x].length)) {
                if ((maze[x][y][0] != 0)) {
                    moveTo(Math.floor((x * scale)), Math.floor((y * scale)));
                    beginFill(15132390, 100);
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor((y * scale)));
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor(((y + 1) * scale)));
                    lineTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                    endFill();
                }
                y = (y + 1);
                goto L_00805;
            }
            x = (x + 1);
            goto L_00765;
        }
    }
    with (_root.game.mazemc) {
        lineStyle((2 * lineThickness), 5066061, 100, true, "normal", "square", "square");
        var x = 0;
    L_00061:
        if ((x < maze.length)) {
            var y = 0;
        L_00101:
            if ((y < maze[x].length)) {
                moveTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                if ((maze[x][y][1] != 0)) {
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor(((y + 1) * scale)));
                }
                moveTo(Math.floor((x * scale)), Math.floor((y * scale)));
                if ((maze[x][y][2] != 0)) {
                    lineTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                }
                y = (y + 1);
                goto L_00101;
            }
            x = (x + 1);
            goto L_00061;
        }
        var x = 0;
    L_00608:
        if ((x < maze.length)) {
            if ((maze[x][0][0] != 0)) {
                moveTo(Math.floor((x * scale)), 0);
                lineTo(Math.floor(((x + 1) * scale)), 0);
            }
            if ((maze[x][(maze[x].length - 1)][0] != 0)) {
                moveTo(Math.floor((x * scale)), Math.floor((maze[x].length * scale)));
                lineTo(Math.floor(((x + 1) * scale)), Math.floor((maze[x].length * scale)));
            }
            x = (x + 1);
            goto L_00608;
        }
        var y = 0;
    L_01093:
        if ((y < maze[0].length)) {
            if ((maze[0][y][0] != 0)) {
                moveTo(0, Math.floor(((y + 1) * scale)));
                lineTo(0, Math.floor((y * scale)));
            }
            if ((maze[(maze.length - 1)][y][0] != 0)) {
                moveTo(Math.floor((maze.length * scale)), Math.floor(((y + 1) * scale)));
                lineTo(Math.floor((maze.length * scale)), Math.floor((y * scale)));
            }
            y = (y + 1);
            goto L_01093;
        }
    }
}
function destroyTank(number) {
    if (_root.soundOn) {
        _root.soundExplosion.start();
        _root.soundExplosion2.start();
    }
    _root.game[("tank" + number)].alive = false;
    _root.game[("tank" + number)]._visible = false;
    _root.endCount = _root.NUMBEROFFRAMESBEFOREEND;
    _root.shake = Math.min(_root.MAXSHAKE, (_root.shake + 7));
    _reg5 = 0;
L_00197:
    if ((_reg5 < _root.NUMBEROFSMOKECLOUDS)) {
        _root.game.createEmptyMovieClip(((("smoke" + number) + "-") + _reg5), _root.game.getNextHighestDepth());
        s = _root.game[((("smoke" + number) + "-") + _reg5)];
        s.lineStyle((15 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_root.game[("tank" + number)]._x + (s.xspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s.y = ((_root.game[("tank" + number)]._y + (s.yspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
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
        goto L_00197;
    }
    _reg5 = 0;
L_01185:
    if ((_reg5 < _root.NUMBEROFFRAGMENTS)) {
        _root.game.mazebg.createEmptyMovieClip(((("fragment" + number) + "-") + _reg5), _root.game.mazebg.getNextHighestDepth());
        f = _root.game.mazebg[((("fragment" + number) + "-") + _reg5)];
        dir = ((Math.random() * 3.141593) * 2);
        speed = ((Math.random() * 3) + 1);
        f.xspeed = ((Math.cos(dir) * (speed / 1.5)) * (_root.SCALE / 50));
        f.yspeed = ((Math.sin(dir) * (speed / 1.5)) * (_root.SCALE / 50));
        f.rotspeed = ((Math.random() * 120) - 60);
        f.active = true;
        f.smokenamebase = ((("smoke-fragment" + number) + "-") + _reg5);
        f.smokecounter = 0;
        f.hitPoints = new Array();
        f.lineStyle(1, 0, 100, false, "none");
        if ((Math.random() > 0.4)) {
            f.beginFill(_root.game[("tank" + number)].baseColor, 100);
        } else {
            f.beginFill(_root.game[("tank" + number)].turretColor, 100);
        }
        point1 = {x: (random(10) - 5), y: (random(10) - 5)};
        point2 = {x: (random(10) - 5), y: (random(10) - 5)};
        point3 = {x: (random(10) - 5), y: (random(10) - 5)};
        point4 = {x: (random(10) - 5), y: (random(10) - 5)};
        center = {x: ((((point1.x + point2.x) + point3.x) + point4.x) / 4), y: ((((point1.y + point2.y) + point3.y) + point4.y) / 4)};
        f.moveTo(((point1.x - center.x) * (_root.SCALE / 50)), ((point1.y - center.y) * (_root.SCALE / 50)));
        f.lineTo(((point2.x - center.x) * (_root.SCALE / 50)), ((point2.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point2.x - center.x) * (_root.SCALE / 50)), y: ((point2.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point3.x - center.x) * (_root.SCALE / 50)), ((point3.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point3.x - center.x) * (_root.SCALE / 50)), y: ((point3.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point4.x - center.x) * (_root.SCALE / 50)), ((point4.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point4.x - center.x) * (_root.SCALE / 50)), y: ((point4.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point1.x - center.x) * (_root.SCALE / 50)), ((point1.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point1.x - center.x) * (_root.SCALE / 50)), y: ((point1.y - center.y) * (_root.SCALE / 50))});
        f.endFill();
        f.spawnCounter = 0;
        f.x = (_root.game[("tank" + number)]._x + (f.xspeed * (random(5) + 2)));
        f.y = (_root.game[("tank" + number)]._y + (f.yspeed * (random(5) + 2)));
        f._x = f.x;
        f._y = f.y;
        f._rotation = random(360);
        f.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            if (this.active) {
                this.spawnCounter = (this.spawnCounter + 1);
                if ((this.spawnCounter % 3)) {
                    _root.game.createEmptyMovieClip(((this.smokenamebase + "-") + this.smokecounter), _root.game.getNextHighestDepth());
                    s = _root.game[((this.smokenamebase + "-") + this.smokecounter)];
                    this.smokecounter = (this.smokecounter + 1);
                    s.lineStyle((3 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), 30);
                    s.moveTo(0, 0);
                    s.lineTo(0, 1);
                    s.xspeed = ((Math.random() - 0.5) * (_root.SCALE / 50));
                    s.yspeed = ((Math.random() - 0.5) * (_root.SCALE / 50));
                    s.x = this._x;
                    s.y = this._y;
                    s._x = s.x;
                    s._y = s.y;
                    s.onEnterFrame = function() {
                        if (_root.frozen) {
                            return;
                        }
                        this._xscale = (this._xscale + 2);
                        this._yscale = (this._yscale + 2);
                        this._alpha = (this._alpha - (3 - (Math.random() * 3)));
                        this.xspeed = (this.xspeed * 0.9);
                        this.yspeed = (this.yspeed * 0.9);
                        this.x = (this.x + this.xspeed);
                        this.y = (this.y + this.yspeed);
                        this._x = this.x;
                        this._y = this.y;
                        if ((this._alpha <= 0)) {
                            this.removeMovieClip();
                        }
                    };
                }
                this.x = (this.x + this.xspeed);
                this.y = (this.y + this.yspeed);
                this._x = this.x;
                this._y = this.y;
                this.xspeed = (this.xspeed * 0.97);
                this.yspeed = (this.yspeed * 0.97);
                this.rotspeed = (this.rotspeed * 0.97);
                this._rotation = (this._rotation + this.rotspeed);
                if (this.hitCheck(this.hitPoints)) {
                    this.active = false;
                }
            }
            if ((!(this.active) || ((Math.abs(this.xspeed) < 0.5) && (Math.abs(this.yspeed) < 0.5)))) {
                this._alpha = (this._alpha - 5);
            }
            if ((this._alpha <= 0)) {
                this.active = false;
                this.removeMovieClip();
            }
        };
        f.hitCheck = function(points) {
            _reg3 = 0;
        L_00017:
            if ((_reg3 < points.length)) {
                point = {x: points[_reg3].x, y: points[_reg3].y};
                this.localToGlobal(point);
                if (_root.game.mazemc.hitTest(point.x, point.y, true)) {
                    return true;
                }
                _reg3 = (_reg3 + 1);
                goto L_00017;
            }
            return false;
        };
        _reg5 = (_reg5 + 1);
        goto L_01185;
    }
}
function lockedControl(owner, weapon) {
    if ((_root.chatPanel.active && (owner.username == _root.MYID))) {
        return true;
    }
    _reg0 = weapon;
    if ((_reg0 !== "laser")) {
        if ((_reg0 === "deathRay")) goto L_00135;
        if ((_reg0 === "remote")) goto L_00151;
        if ((_reg0 === "elToro")) goto L_00161;
    } else {
        return !(owner.laserReady);
        goto L_00183;
        return !(owner.deathRayReady);
        goto L_00183;
        return owner.remoteControlling;
        return !(owner.elToroReady);
    }
    return false;
}
function weaponReady(owner, weapon) {
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00174;
        if ((_reg0 === "frag")) goto L_00189;
        if ((_reg0 === "gatling")) goto L_00200;
        if ((_reg0 === "homing")) goto L_00215;
        if ((_reg0 === "mine")) goto L_00230;
        if ((_reg0 === "remote")) goto L_00241;
        if ((_reg0 === "electric")) goto L_00257;
        if ((_reg0 === "deathRay")) goto L_00272;
        if ((_reg0 === "elToro")) goto L_00287;
    } else {
        return (owner.bulletsFired < _root.settingsMaxBullets);
        goto L_00302;
        return owner.laserReady;
        goto L_00302;
        return true;
        goto L_00302;
        return owner.gatlingReady;
        goto L_00302;
        return owner.homingReady;
        goto L_00302;
        return true;
        goto L_00302;
        return !(owner.remoteControlling);
        goto L_00302;
        return owner.electricReady;
        goto L_00302;
        return owner.deathRayReady;
        goto L_00302;
        return owner.elToroReady;
    }
}
function setWeapon(owner, weapon) {
    owner.currentWeapon = weapon;
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00675;
    } else {
        owner.turret.gotoAndStop(1);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        goto L_01529;
        owner.turret.gotoAndStop(5);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 2.7), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 2.7), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.base._width) / 4), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[5] = {x: (owner.base._width / 4), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[6] = {x: 0, y: (((0 - owner.turret._height) / 16) * 11.5)};
        owner.hitPointsFront[7] = {x: 0, y: (((0 - owner.turret._height) / 16) * 9)};
        _root.setEquipment(owner, "aimer");
    }
    _reg3 = new Color(owner.turret.background);
    _reg3.setRGB(owner.turretColor);
}
function setEquipment(owner, equ) {
    owner.equipment.removeMovieClip();
    owner.currentEquipment = equ;
    _reg0 = equ;
    if ((_reg0 !== "none")) {
        if ((_reg0 === "aimer")) goto L_00081;
    } else {
        goto L_00108;
        owner.equipment = _root.addAimer(owner);
    }
}
function fireWeapon(owner, weapon) {
    if ((owner.nextBulletId == undefined)) {
        owner.nextBulletId = 0;
    }
    trace(("Fire " + weapon));
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00204;
        if ((_reg0 === "frag")) goto L_00224;
        if ((_reg0 === "gatling")) goto L_00244;
        if ((_reg0 === "deathRay")) goto L_00264;
        if ((_reg0 === "homing")) goto L_00284;
        if ((_reg0 === "mine")) goto L_00304;
        if ((_reg0 === "remote")) goto L_00324;
        if ((_reg0 === "electric")) goto L_00344;
    } else {
        fireBullet(owner);
        goto L_00364;
        fireLaser(owner);
        goto L_00364;
        fireFrag(owner);
        goto L_00364;
        fireGatling(owner);
        goto L_00364;
        fireDeathRay(owner);
        goto L_00364;
        fireHoming(owner);
        goto L_00364;
        layMine(owner);
        goto L_00364;
        fireRemote(owner);
        goto L_00364;
        fireElectric(owner);
    }
}
function fireBullet(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundBullet.start();
    }
    bulletDepth = _root.game.getNextHighestDepth();
    bulletName = ("bullet" + bulletDepth);
    bullet = _root.game.attachMovie("bullet", bulletName, bulletDepth);
    owner.swapDepths(bullet);
    bullet.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet._x = bullet.x;
    bullet._y = bullet.y;
    bullet._xscale = (100 * (_root.SCALE / 50));
    bullet._yscale = (100 * (_root.SCALE / 50));
    bullet.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.lifetime = BULLETLIFETIME;
    bullet.deadly = BULLETDEADLY;
    bullet.owner = owner;
    bullet.id = ((owner.username + ".") + owner.nextBulletId);
    owner.nextBulletId = (owner.nextBulletId + 1);
    owner.bulletsFired = (owner.bulletsFired + 1);
}
function fireLaser(owner) {
    if (_root.soundOn) {
        _root.soundLaser.start();
    }
    laserDepth = _root.game.getNextHighestDepth();
    laserName = ("laser" + laserDepth);
    laser = _root.game.attachMovie("laser", laserName, laserDepth);
    owner.swapDepths(laser);
    laser._x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    laser._y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    laser.x = 0;
    laser.y = 0;
    laser.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * LASERSPEED) / LASERHITCHECKINTERVALS) * (_root.SCALE / 50));
    laser.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * LASERSPEED) / LASERHITCHECKINTERVALS) * (_root.SCALE / 50));
    laser.lifetime = LASERLIFETIME;
    laser.deadly = LASERDEADLY;
    laser.active = true;
    laser.owner = owner;
    laser.id = owner.username;
    laser.laserColor = owner.turretColor;
    laser.moveTo(0, 0);
    owner.laserReady = false;
    setEquipment(owner, "none");
}
function addAimer(owner) {
    aimerDepth = _root.game.getNextHighestDepth();
    aimerName = ("aimer" + aimerDepth);
    aimer = _root.game.attachMovie("aimer", aimerName, aimerDepth);
    owner.swapDepths(aimer);
    aimer.owner = owner;
    aimer.aimerColor = owner.turretColor;
    return aimer;
}
stop();
var HOST = _root.SELECTEDHOST;
var PORT = 12321;
var MYID = _root.loginInfo.p1n;
var NUMBEROFGAMES;
var GAMEPREVIEWWIDTH = 170;
var GAMEPREVIEWHEIGHT = 60;
var NUMBEROFSCOREBOARDS;
var SCOREBOARDWIDTH = 150;
var LATESTGAMELIST;
var TIMEBETWEENGAMELISTREQUESTS = 125;
var AUTHENTICATED = false;
var PLAYERS = new Object();
var TANKS;
var CURRENTACTIVEPLAYERS;
var MYTANK;
var MASTER = false;
var MODE = "Death Match";
var STATE = 0;
var UNANSWEREDREQUESTS = new Object();
MOVIEWIDTH = 692;
MOVIEHEIGHT = 480;
HEIGHTTOBOTTOM = 80;
STARTWEAPON = "bullet";
BULLETSPEED = 4.5;
BULLETLIFETIME = 250;
LASERSPEED = 70;
LASERLIFETIME = 8;
AIMERLENGTH = 200;
if (DEBUG) {
    CRATESPAWNTIMEBASE = 0;
    CRATESPAWNTIMERANDOM = 0;
    CRATESPAWNMAZESIZESCALE = 2000;
} else {
    CRATESPAWNTIMEBASE = 350;
    CRATESPAWNTIMERANDOM = 200;
    CRATESPAWNMAZESIZESCALE = 2000;
}
BULLETHITCHECKINTERVALS = 7;
LASERHITCHECKINTERVALS = 70;
AIMERHITCHECKINTERVALS = 100;
BULLETDEADLY = 0;
LASERDEADLY = 7;
AIMERACTIVE = 7;
NUMBEROFFRAGMENTS = 8;
NUMBEROFSMOKECLOUDS = 10;
NUMBEROFPUFFCLOUDS = 0;
NUMBEROFDUSTCLOUDS = 20;
NUMBEROFFRAMESBEFOREEND = 125;
NUMBEROFFRAMESFROZEN = 50;
NUMBEROFFRAMESBEFORERESET = 5;
MAXSHAKE = 8;
gameListRequestCount = TIMEBETWEENGAMELISTREQUESTS;
endCount = -1;
resetCount = -1;
shake = 0;
_reg0 = 0;
gameY = _reg0;
gameX = _reg0;
crateTimer = ((CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM)) * _root.settingsCrateSpawnModifier);
settingsActiveWeapons = new Array("laser");
var oldTurnLeft = false;
var oldTurnRight = false;
var oldForward = false;
var oldBackup = false;
var oldFire = false;
var updateCount = 0;
var oldBulletSpeeds = new Object();
var unsynchedSlaveBullets = new Array();
onEnterFrame = function() {
    if ((STATE == 3)) {
        gameListRequestCount = (gameListRequestCount - 1);
        if ((gameListRequestCount == 0)) {
            gameListRequestCount = TIMEBETWEENGAMELISTREQUESTS;
            requestGames();
        }
    }
    if ((STATE == 9)) {
        if (_root.MASTER) {
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                turnLeft = MYTANK.turnLeft;
            } else {
                turnLeft = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                forward = MYTANK.forward;
            } else {
                forward = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                turnRight = MYTANK.turnRight;
            } else {
                turnRight = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                backup = MYTANK.backup;
            } else {
                backup = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                fire = MYTANK.fire;
            } else {
                fire = false;
            }
            if ((((turnLeft || forward) || turnRight) || backup)) {
                updateCount = (updateCount + 1);
            }
            PLAYERS[_root.MYID].turnLeft = turnLeft;
            PLAYERS[_root.MYID].forward = forward;
            PLAYERS[_root.MYID].turnRight = turnRight;
            PLAYERS[_root.MYID].backup = backup;
            PLAYERS[_root.MYID].fire = fire;
            if (((((((oldTurnLeft != turnLeft) || (oldTurnRight != turnRight)) || (oldForward != forward)) || (oldBackup != backup)) || (oldFire != fire)) || (updateCount >= 10))) {
                updateCount = 0;
                sendPlayerUpdateToSlaves();
            }
            oldTurnLeft = turnLeft;
            oldTurnRight = turnRight;
            oldForward = forward;
            oldBackup = backup;
            oldFire = fire;
            _reg20 = new Array();
            /* for-in enumerate */ __enum = _root.game;
            /* expr */ null;
        L_01001:
            _reg0 = undefined;
            if ((0 != null)) {
                _reg15 = _reg0;
                if ((_reg15.indexOf("bullet") == 0)) {
                    _reg4 = _root.game[_reg15];
                    _reg8 = oldBulletSpeeds[_reg15];
                    if (((_reg8.x != _reg4.xSpeed) || (_reg8.y != _reg4.ySpeed))) {
                        _reg20.push({x: _reg4.x, y: _reg4.y, xSpeed: _reg4.xSpeed, ySpeed: _reg4.ySpeed, id: _reg4.id, lifetime: _reg4.lifetime});
                        oldBulletSpeeds[_reg15] = {x: _reg4.xSpeed, y: _reg4.ySpeed};
                    }
                }
                goto L_01001;
            }
            if ((_reg20.length > 0)) {
                sendBulletUpdateToSlaves(_reg20);
            }
            aliveCount = 0;
            /* for-in enumerate */ __enum = PLAYERS;
            /* expr */ null;
        L_01335:
            _reg0 = undefined;
            if ((0 != null)) {
                _reg22 = _reg0;
                if (PLAYERS[_reg22].tank.alive) {
                    aliveCount = (aliveCount + 1);
                }
                goto L_01335;
            }
            if ((aliveCount <= 1)) {
                if ((endCount >= 0)) {
                    endCount = (endCount - 1);
                }
                if ((endCount == NUMBEROFFRAMESFROZEN)) {
                    _root.game.tank0.turret.stop();
                    _root.game.tank1.turret.stop();
                    _root.game.tank2.turret.stop();
                    _reg9 = 0;
                    _reg21 = 0;
                    _reg18 = "";
                    /* for-in enumerate */ __enum = PLAYERS;
                    /* expr */ null;
                L_01655:
                    _reg0 = undefined;
                    if ((0 != null)) {
                        _reg22 = _reg0;
                        if (!(PLAYERS[_reg22].tank.alive)) {
                            _reg9 = (_reg9 + Math.max(1, PLAYERS[_reg22].e));
                            goto L_01655;
                        }
                        _reg18 = _reg22;
                        _reg21 = Math.max(1, PLAYERS[_reg22].e);
                        goto L_01655;
                    }
                    _reg23 = Math.round(Math.min(20, Math.max(1, (10 + ((_reg9 - _reg21) / 100)))));
                    PLAYERS[_reg22].e = (Number(PLAYERS[_reg22].e) + _reg23);
                    sendRoundEndedToSlaves(_reg18);
                    sendRoundEndedToServer(_reg18, _reg23);
                    if (_root.leaveGameRequested) {
                        _root.leaveGameRequested = false;
                        sendLeaveGameToServer();
                    }
                }
                if ((endCount == 0)) {
                    sendCleanUpRoundToSlaves();
                    resetCount = NUMBEROFFRAMESBEFORERESET;
                }
            }
            if (!(frozen)) {
                crateTimer = (crateTimer - 1);
            }
            if ((!(frozen) && (crateTimer <= 0))) {
                crateTimer = (((CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM)) + (CRATESPAWNMAZESIZESCALE / _root.reachable.length)) * _root.settingsCrateSpawnModifier);
                pos = 0;
                _reg7 = true;
                _reg10 = -1;
                _reg19 = false;
                if ((_root.numberOfCrates >= _root.settingsMaxCrates)) {
                    _reg19 = true;
                }
            L_02289:
                if ((((_root.reachable[pos].used || _reg7) && (_reg10 < 5)) && !(_reg19))) {
                    pos = random(_root.reachable.length);
                    _reg7 = false;
                    _reg10 = (_reg10 + 1);
                    _reg3 = 0;
                L_02417:
                    if ((_reg3 < _root.TANKS)) {
                        _reg5 = Math.floor((_root.game[("tank" + _reg3)].x / SCALE));
                        _reg6 = Math.floor((_root.game[("tank" + _reg3)].y / SCALE));
                        if ((((Math.abs((_root.reachable[pos].x - _reg5)) + Math.abs((_root.reachable[pos].y - _reg6))) <= 1) && _root.game[("tank" + _reg3)].alive)) {
                            _reg7 = true;
                        }
                        _reg3 = (_reg3 + 1);
                        goto L_02417;
                    }
                    goto L_02289;
                }
                rot = ((Math.random() * 90) - 45);
                weapon = random(_root.settingsActiveWeapons.length);
                if (((_reg10 < 5) && !(_reg19))) {
                    _root.spawnCrate(pos, rot, weapon);
                    sendCrateSpawnToSlaves(pos, rot, weapon);
                }
            }
        } else {
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                turnLeft = MYTANK.turnLeft;
            } else {
                turnLeft = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                forward = MYTANK.forward;
            } else {
                forward = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                turnRight = MYTANK.turnRight;
            } else {
                turnRight = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                backup = MYTANK.backup;
            } else {
                backup = false;
            }
            if (((MYTANK.alive && !(_root.frozen)) && !(_root.chatPanel.active))) {
                fire = MYTANK.fire;
            } else {
                fire = false;
            }
            if ((((turnLeft || forward) || turnRight) || backup)) {
                updateCount = (updateCount + 1);
            }
            PLAYERS[_root.MYID].turnLeft = turnLeft;
            PLAYERS[_root.MYID].forward = forward;
            PLAYERS[_root.MYID].turnRight = turnRight;
            PLAYERS[_root.MYID].backup = backup;
            PLAYERS[_root.MYID].fire = fire;
            if (((((((oldTurnLeft != turnLeft) || (oldTurnRight != turnRight)) || (oldForward != forward)) || (oldBackup != backup)) || (oldFire != fire)) || (updateCount >= 10))) {
                updateCount = 0;
                sendPlayerUpdateToMaster();
            }
            oldTurnLeft = turnLeft;
            oldTurnRight = turnRight;
            oldForward = forward;
            oldBackup = backup;
            oldFire = fire;
            _reg3 = 0;
        L_03733:
            if ((_reg3 < unsynchedSlaveBullets.length)) {
                /* for-in enumerate */ __enum = _root.game;
                /* expr */ null;
            L_03763:
                _reg0 = undefined;
                if ((0 != null)) {
                    _reg15 = _reg0;
                    if ((_reg15.indexOf("bullet") == 0)) {
                        _reg2 = _root.game[_reg15];
                        if ((_reg2.id != unsynchedSlaveBullets[_reg3].id)) goto L_04094;
                        _reg2.x = unsynchedSlaveBullets[_reg3].x;
                        _reg2.y = unsynchedSlaveBullets[_reg3].y;
                        _reg2.xSpeed = unsynchedSlaveBullets[_reg3].xSpeed;
                        _reg2.ySpeed = unsynchedSlaveBullets[_reg3].ySpeed;
                        _reg2.x = (_reg2.x + (_reg2.xSpeed * _root.BULLETHITCHECKINTERVALS));
                        _reg2.y = (_reg2.y + (_reg2.ySpeed * _root.BULLETHITCHECKINTERVALS));
                        _reg2.lifetime = unsynchedSlaveBullets[_reg3].lifetime;
                        unsynchedSlaveBullets.splice(_reg3, 1);
                        _reg3 = (_reg3 - 1);
                    } else {
                        goto L_03763;
                    }
                L_04099:
                    if ((0 != null)) goto L_04099;
                }
                _reg3 = (_reg3 + 1);
                goto L_03733;
            }
        }
    } else {
        if ((STATE == 7)) {
            if (_root.MASTER) {
                if ((resetCount >= 0)) {
                    resetCount = (resetCount - 1);
                }
                if ((resetCount == 0)) {
                    endCount = (NUMBEROFFRAMESBEFOREEND + NUMBEROFFRAMESFROZEN);
                    generateMasterMazeAndStartCountdown();
                }
            }
        } else {
            if ((STATE == 6)) {
                if (_root.leaveGameRequested) {
                    _root.leaveGameRequested = false;
                    sendLeaveGameToServer();
                }
            }
        }
    }
};
_root.leaveGame._visible = false;
_root.leaveGameRequested = false;
var connection = new XMLSocket();
connection.onConnect = function(success) {
    if (success) {
        STATE = 1;
        requestAuthenticatedPlayerInfo();
    } else {
        displayErrorMessage("Couldn't connect to game server. Please wait a while and try again");
    }
};
connection.onClose = function() {
    trace("Connection lost");
    _root.MASTER = false;
    _root.leaveGameRequested = false;
    _root.leaveGame._visible = false;
    cleanUpRound();
    removeScoreboards();
    clearGameState();
    removeGamePanels();
    removeVariousUI();
    removeChatPanel();
    removeContactingServerIcon();
    removeWaitingIcon();
    displayErrorMessage("Lost connection to server");
    STATE = 0;
};
connection.onXML = function(doc) {
    if (VERBOSE) {
        trace(("Received XML: " + doc));
    }
    _reg0 = doc.firstChild.attributes.type;
    if ((_reg0 !== "result")) {
        if ((_reg0 === "playerjoinedgame")) goto L_02189;
        if ((_reg0 === "playerleftgame")) goto L_02305;
        if ((_reg0 === "masterelected")) goto L_02636;
        if ((_reg0 === "gamestate")) goto L_02964;
        if ((_reg0 === "updateslaves")) goto L_03089;
        if ((_reg0 === "updatemaster")) goto L_04585;
        if ((_reg0 === "ping")) goto L_04898;
        if ((_reg0 === "gameended")) goto L_04999;
        if ((_reg0 === "chat")) goto L_05260;
        if ((_reg0 === "gamechat")) goto L_05369;
        if ((_reg0 === "playerchat")) goto L_05473;
        if ((_reg0 === "error")) goto L_05618;
    } else {
        if ((UNANSWEREDREQUESTS[doc.firstChild.attributes.id] != undefined)) {
            _reg11 = UNANSWEREDREQUESTS[doc.firstChild.attributes.id];
            UNANSWEREDREQUESTS[doc.firstChild.attributes.id] = undefined;
            _reg0 = _reg11;
            if ((_reg0 !== "authenticate")) {
                if ((_reg0 === "listgames")) goto L_00720;
                if ((_reg0 === "joingame")) goto L_01437;
                if ((_reg0 === "joinrandomgame")) goto L_01437;
                if ((_reg0 === "creategame")) goto L_01637;
                if ((_reg0 === "leavegame")) goto L_01837;
            } else {
                removeContactingServerIcon();
                if ((STATE == 1)) {
                    if ((doc.firstChild.childNodes[1].firstChild.nodeValue == "true")) {
                        _root.AUTHENTICATED = true;
                        insertChatPanel();
                        _root.chatMessagesPanel.insertMessage("Welcome to the TankTrouble chat!", "info", "System");
                        _root.chatMessagesPanel.insertMessage("Activate the chat by pressing Enter. Type /h for further help", "info", "System");
                        STATE = 2;
                        requestGames();
                    } else {
                        displayErrorMessage(("Couldn't authenticate with the game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue));
                    }
                } else {
                    if (VERBOSE) {
                        trace(("RECEIVED WRONG authenticate MESSAGE: " + STATE));
                    }
                }
                goto L_02142;
                if ((doc.firstChild.childNodes[1].firstChild.nodeValue == "true")) {
                    if ((STATE <= 3)) {
                        _reg10 = (doc.firstChild.childNodes[2].childNodes[1].firstChild.nodeValue == "true");
                        updateGamePanels(doc.firstChild.childNodes[2].childNodes[3], _reg10);
                        if (_reg10) {
                            if (!(_root.randomGamePanel)) {
                                insertRandomGamePanel();
                            }
                        } else {
                            removeRandomGamePanel();
                        }
                        _root.CURRENTGAMESONSERVER = parseInt(doc.firstChild.childNodes[2].childNodes[0].firstChild.nodeValue);
                        _root.MAXGAMESONSERVER = parseInt(doc.firstChild.childNodes[2].childNodes[2].firstChild.nodeValue);
                        if ((!(_root.newGamePanel) && (_root.CURRENTGAMESONSERVER < _root.MAXGAMESONSERVER))) {
                            insertCreateGamePanel();
                        } else {
                            if ((_root.CURRENTGAMESONSERVER >= _root.MAXGAMESONSERVER)) {
                                removeCreateGamePanel();
                            }
                        }
                        if (!(_root.flagAndTextPanel)) {
                            insertVariousUI();
                        } else {
                            _root.flagAndTextPanel.message.text = (((((("You are connected to " + _root.SELECTEDCOUNTRY) + " (") + _root.CURRENTGAMESONSERVER) + " game") + ((_root.CURRENTGAMESONSERVER != 1) ? "s" : "")) + ")");
                        }
                    }
                    if ((STATE == 2)) {
                        STATE = 3;
                    }
                } else {
                    displayErrorMessage(("Couldn't retrieve game list from game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue));
                }
                goto L_02142;
                if ((doc.firstChild.childNodes[1].firstChild.nodeValue == "true")) {
                    _root.leaveGame.update();
                    _root.leaveGame._visible = true;
                } else {
                    displayErrorMessage(("Couldn't join game on game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue));
                    removeWaitingIcon();
                    STATE = 2;
                    requestGames();
                }
                goto L_02142;
                if ((doc.firstChild.childNodes[1].firstChild.nodeValue == "true")) {
                    _root.leaveGame.update();
                    _root.leaveGame._visible = true;
                } else {
                    displayErrorMessage(("Couldn't create and join game on game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue));
                    removeWaitingIcon();
                    STATE = 2;
                    requestGames();
                }
                goto L_02142;
                if ((doc.firstChild.childNodes[1].firstChild.nodeValue == "true")) {
                    _root.chatMessagesPanel.insertMessage(("You left the game: " + doc.firstChild.firstChild.firstChild.nodeValue), "info", "System");
                    _root.MASTER = false;
                    _root.leaveGameRequested = false;
                    _root.leaveGame._visible = false;
                    cleanUpRound();
                    removeScoreboards();
                    clearGameState();
                    removeWaitingIcon();
                    STATE = 2;
                    requestGames();
                } else {
                    displayErrorMessage(("Couldn't leave game: " + doc.firstChild.childNodes[0].firstChild.nodeValue));
                }
            }
        } else {
            if (VERBOSE) {
                trace(("RECEIVED RESPONSE WHICH DID NOT MATCH A REQUEST: " + doc.firstChild.attributes.id));
            }
        }
        goto L_05678;
        if ((STATE >= 6)) {
            _root.chatMessagesPanel.insertMessage((doc.firstChild.firstChild.firstChild.nodeValue + " joined the game"), "info", "System");
        } else {
            if (VERBOSE) {
                trace(("RECEIVED WRONG playerjoinedgame MESSAGE: " + STATE));
            }
        }
        goto L_05678;
        if ((STATE >= 6)) {
            _root.chatMessagesPanel.insertMessage((doc.firstChild.firstChild.firstChild.nodeValue + " left the game"), "info", "System");
            _reg3 = 0;
        L_02405:
            if ((_reg3 < _root.TANKS)) {
                if ((_root.game[("tank" + _reg3)].username == doc.firstChild.firstChild.firstChild.nodeValue)) {
                    if (_root.game[("tank" + _reg3)].alive) {
                        _root.chatMessagesPanel.insertMessage("Let him burn!", "info", "System");
                        destroyTank(_reg3);
                    }
                }
                _reg3 = (_reg3 + 1);
                goto L_02405;
            }
            delete PLAYERS[doc.firstChild.firstChild.firstChild.nodeValue];
        } else {
            if (VERBOSE) {
                trace(("RECEIVED WRONG playerleftgame MESSAGE: " + STATE));
            }
        }
        goto L_05678;
        if ((STATE == 6)) {
            if ((doc.firstChild.firstChild.firstChild.nodeValue == _root.loginInfo.p1n)) {
                _root.MASTER = true;
                if (DEBUG) {
                    _reg9 = _root.createTextField("debugMessage", _root.getNextHighestDepth(), 0, 0, 400, 200);
                    _reg7 = new TextFormat();
                    _reg7.color = 16711680;
                    _reg7.size = 18;
                    _reg7.font = "Arial";
                    _reg9.setNewTextFormat(_reg7);
                    _reg9.text = "M";
                }
            } else {
                if (VERBOSE) {
                    trace(("RECEIVED WRONG masterelected player id: " + doc.firstChild.firstChild.firstChild.nodeValue));
                }
            }
        } else {
            if (VERBOSE) {
                trace(("RECEIVED WRONG masterelected MESSAGE: " + STATE));
            }
        }
        goto L_05678;
        if ((STATE >= 6)) {
            setupGameState(doc);
            if (((STATE == 6) && _root.MASTER)) {
                generateMasterMazeAndStartCountdown();
            }
        } else {
            if (VERBOSE) {
                trace(("RECEIVED WRONG gamestate MESSAGE: " + STATE));
            }
        }
        goto L_05678;
        removeWaitingIcon();
        _reg5 = doc.firstChild.firstChild.firstChild.nodeValue;
        _reg6 = _reg5.indexOf(":");
        _reg8 = _reg5.substr(0, _reg6);
        _reg4 = new XML(Base64.Decode(_reg5.substr((_reg6 + 1))));
        _reg0 = _reg8;
        if ((_reg0 !== "maze")) {
            if ((_reg0 === "countdown")) goto L_03540;
            if ((_reg0 === "roundstarted")) goto L_03640;
            if ((_reg0 === "roundended")) goto L_03776;
            if ((_reg0 === "cleanup")) goto L_03958;
            if ((_reg0 === "playerupdate")) goto L_04053;
            if ((_reg0 === "bulletupdate")) goto L_04153;
            if ((_reg0 === "crate")) goto L_04253;
            if ((_reg0 === "weapon")) goto L_04353;
            if ((_reg0 === "kill")) goto L_04453;
        } else {
            if ((((STATE == 6) || (STATE == 7)) && !(_root.MASTER))) {
                setupSlaveMaze(_reg4.firstChild);
                _root.frozen = true;
                STATE = 8;
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG maze MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if ((STATE == 8)) {
                insertCountdownPanel(_reg4.firstChild.firstChild.nodeValue);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG countdown MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if ((STATE == 8)) {
                insertCountdownPanel("GO!");
                _root.frozen = false;
                if (_root.MASTER) {
                    sendRoundStartedToServer();
                }
                STATE = 9;
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG roundstarted MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if ((STATE == 9)) {
                _root.frozen = true;
                if (_root.leaveGameRequested) {
                    _root.leaveGameRequested = false;
                    sendLeaveGameToServer();
                } else {
                    PLAYERS[_reg4.firstChild.firstChild.nodeValue].scoreboardPanel.scoreboard.add(1);
                }
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG roundended MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if ((STATE == 9)) {
                cleanUpRound();
                STATE = 7;
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG cleanup MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if (((STATE == 9) && !(_root.MASTER))) {
                updateSlavePlayer(_reg4);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG playerupdate MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if (((STATE == 9) && !(_root.MASTER))) {
                updateSlaveBullets(_reg4);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG bulletupdate MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if (((STATE == 9) && !(_root.MASTER))) {
                spawnSlaveCrate(_reg4);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG crate MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if (((STATE == 9) && !(_root.MASTER))) {
                setSlaveWeapon(_reg4);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG weapon MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
            if (((STATE == 9) && !(_root.MASTER))) {
                killPlayer(_reg4);
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG kill MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04580;
        }
        if (VERBOSE) {
            trace(("RECEIVED WRONG updateslaves MESSAGE: " + doc));
        }
        goto L_05678;
        _reg5 = doc.firstChild.firstChild.firstChild.nodeValue;
        _reg6 = _reg5.indexOf(":");
        _reg8 = _reg5.substr(0, _reg6);
        _reg4 = new XML(Base64.Decode(_reg5.substr((_reg6 + 1))));
        _reg0 = _reg8;
        if ((_reg0 !== "playerupdate")) {
        } else {
            if (((STATE == 9) && _root.MASTER)) {
                updateMasterPlayer(_reg4);
                sendPlayerUpdateToSlaves();
            } else {
                if (VERBOSE) {
                    trace(((("RECEIVED WRONG playerupdate MESSAGE: " + STATE) + " ") + doc));
                }
            }
            goto L_04893;
        }
        if (VERBOSE) {
            trace(("RECEIVED WRONG updatemaster MESSAGE: " + doc));
        }
        goto L_05678;
        if ((STATE >= 2)) {
            sendPingResultToServer(doc.firstChild.attributes.id);
        } else {
            if (VERBOSE) {
                trace(((("RECEIVED WRONG ping MESSAGE: " + STATE) + " ") + doc));
            }
        }
        goto L_05678;
        if ((STATE >= 4)) {
            _root.chatMessagesPanel.insertMessage(("The game ended: " + doc.firstChild.firstChild.firstChild.nodeValue), "info", "System");
            _root.MASTER = false;
            _root.leaveGameRequested = false;
            _root.leaveGame._visible = false;
            cleanUpRound();
            removeScoreboards();
            clearGameState();
            removeWaitingIcon();
            STATE = 2;
            requestGames();
        } else {
            if (VERBOSE) {
                trace(((("RECEIVED WRONG gameended MESSAGE: " + STATE) + " ") + doc));
            }
        }
        goto L_05678;
        _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue, "chat", doc.firstChild.childNodes[1].firstChild.nodeValue);
        goto L_05678;
        goto L_05678;
        _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue, "gamechat", doc.firstChild.childNodes[1].firstChild.nodeValue);
        goto L_05678;
        _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue, "privatechat", doc.firstChild.childNodes[1].firstChild.nodeValue);
        _root.PREVIOUS_PRIVATE_SENDER = doc.firstChild.childNodes[1].firstChild.nodeValue;
        goto L_05678;
        displayErrorMessage(doc.firstChild.firstChild.nodeValue);
        goto L_05678;
    }
    if (VERBOSE) {
        trace(("UNKNOWN MESSAGE RECEIVED: " + STATE));
    }
};
if (!(connection.connect(HOST, PORT))) {
    displayErrorMessage("Couldn't connect to game server. Please wait a while and try again.");
}
