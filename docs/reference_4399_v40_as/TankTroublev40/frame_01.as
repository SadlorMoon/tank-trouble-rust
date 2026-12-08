// Source: 4399_TankTroublev40.swf (SHA-256: beb18e24794449ac...)
// Main Timeline Frame 1

function shuffleMessage(m) {
    _reg1 = m.split("&");
    _reg2 = 0;
L_00037:
    if ((_reg2 < _reg1.length)) {
        _reg3 = Math.floor((Math.random() * _reg1.length));
        _reg4 = _reg1[_reg2];
        _reg1[_reg2] = _reg1[_reg3];
        _reg1[_reg3] = _reg4;
        _reg2 = (_reg2 + 1);
        goto L_00037;
    }
    return _reg1.join("&");
}
function decodeMessage(m) {
    _reg4 = {};
    _reg3 = Base64.Decode(m).split("&");
    _reg1 = 0;
L_00072:
    if ((_reg1 < _reg3.length)) {
        _reg2 = _reg3[_reg1].split("=");
        _reg4[_reg2[0]] = _reg2[1];
        _reg1 = (_reg1 + 1);
        goto L_00072;
    }
    return _reg4;
}
function squaredDistanceToLine(a, b, p) {
    _reg3 = {x: (p.x - a.x), y: (p.y - a.y)};
    _reg2 = {x: (b.x - a.x), y: (b.y - a.y)};
    _reg8 = ((_reg2.x * _reg2.x) + (_reg2.y * _reg2.y));
    _reg6 = (((_reg3.x * _reg2.x) + (_reg3.y * _reg2.y)) / _reg8);
    if ((_reg6 < 0)) {
        return ((_reg3.x * _reg3.x) + (_reg3.y * _reg3.y));
    } else {
        if ((_reg6 > 1)) {
            return (((b.x - p.x) * (b.x - p.x)) + ((b.y - p.y) * (b.y - p.y)));
        } else {
            _reg7 = {x: (a.x + (_reg2.x * _reg6)), y: (a.y + (_reg2.y * _reg6))};
            return (((_reg7.x - p.x) * (_reg7.x - p.x)) + ((_reg7.y - p.y) * (_reg7.y - p.y)));
        }
    }
}
function visitSite() {
}
function setMousePos(ex, ey) {
    _root.xMouse = ex;
    _root.yMouse = ey;
}
function uploadGameStatistics(theLink) {
    if (((_root.unsentScraps == undefined) || (_root.unsentScraps == 0))) {
        if (((theLink != undefined) && (theLink != ""))) {
            urlString = (("javascript: window.open(\"" + theLink) + "\", \"_self\");");
            if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00132;
        }
        return;
    }
    _reg16 = "http://www.pixvi.net/includes/updateGameStatistics.php?q=";
    _reg6 = "";
    if (_root.loginInfo.rankedMatch) {
        _reg6 = (_reg6 + "ranked");
    }
    _reg6 = (_reg6 + ("&players=" + (!(_root.AIEnabled) ? _root.TANKS : 1)));
    _reg6 = (_reg6 + ("&rounds=" + _root.unsentRoundsCompleted));
    _reg6 = (_reg6 + ("&tanksScrapped=" + _root.unsentScraps));
    if (_root.loginInfo.rankedMatch) {
        _reg5 = new Array();
        _reg3 = 0;
    L_00330:
        if ((_reg3 < _root.unsentKills.length)) {
            if ((_reg5[_root.unsentKills[_reg3][0]] == undefined)) {
                _reg5[_root.unsentKills[_reg3][0]] = {kills: 0, suicides: 0, deaths: 0, victories: 0, experience: 0};
            }
            if ((_reg5[_root.unsentKills[_reg3][1]] == undefined)) {
                _reg5[_root.unsentKills[_reg3][1]] = {kills: 0, suicides: 0, deaths: 0, victories: 0, experience: 0};
            }
            if ((_root.unsentKills[_reg3][0] == _root.unsentKills[_reg3][1])) {
                _reg5[_root.unsentKills[_reg3][0]].suicides = (_reg5[_root.unsentKills[_reg3][0]].suicides + 1);
            } else {
                _reg5[_root.unsentKills[_reg3][0]].kills = (_reg5[_root.unsentKills[_reg3][0]].kills + 1);
            }
            _reg5[_root.unsentKills[_reg3][1]].deaths = (_reg5[_root.unsentKills[_reg3][1]].deaths + 1);
            _reg3 = (_reg3 + 1);
            goto L_00330;
        }
        _reg3 = 0;
    L_00912:
        if ((_reg3 < _root.unsentVictories.length)) {
            if ((_reg5[_root.unsentVictories[_reg3][0]] == undefined)) {
                _reg5[_root.unsentVictories[_reg3][0]] = {kills: 0, suicides: 0, deaths: 0, victories: 0, experience: 0};
            }
            _reg5[_root.unsentVictories[_reg3][0]].victories = (_reg5[_root.unsentVictories[_reg3][0]].victories + 1);
            _reg5[_root.unsentVictories[_reg3][0]].experience = (_reg5[_root.unsentVictories[_reg3][0]].experience + _root.unsentVictories[_reg3][1]);
            _reg3 = (_reg3 + 1);
            goto L_00912;
        }
        _reg7 = new Array();
        _reg3 = 0;
    L_01286:
        if ((_reg3 < _root.unsentKills.length)) {
            if ((_reg7[((_root.unsentKills[_reg3][0] + ",") + _root.unsentKills[_reg3][1])] == undefined)) {
                _reg7[((_root.unsentKills[_reg3][0] + ",") + _root.unsentKills[_reg3][1])] = 0;
            }
            _reg7[((_root.unsentKills[_reg3][0] + ",") + _root.unsentKills[_reg3][1])] = (_reg7[((_root.unsentKills[_reg3][0] + ",") + _root.unsentKills[_reg3][1])] + 1);
            _reg3 = (_reg3 + 1);
            goto L_01286;
        }
        _reg3 = 0;
        /* for-in enumerate */ __enum = _reg5;
        /* expr */ null;
    L_01612:
        _reg0 = undefined;
        if ((0 != null)) {
            key = _reg0;
            _reg4 = _reg5[key];
            _reg6 = (_reg6 + ((((((((((((((((((((((("&p" + _reg3) + "=") + key) + "&k") + _reg3) + "=") + _reg4.kills) + "&s") + _reg3) + "=") + _reg4.suicides) + "&d") + _reg3) + "=") + _reg4.deaths) + "&v") + _reg3) + "=") + _reg4.victories) + "&e") + _reg3) + "=") + _reg4.experience));
            _reg3 = (_reg3 + 1);
            goto L_01612;
        }
        _reg3 = 0;
        /* for-in enumerate */ __enum = _reg7;
        /* expr */ null;
    L_01851:
        _reg0 = undefined;
        if ((0 != null)) {
            key = _reg0;
            _reg9 = _reg7[key];
            _reg10 = key.split(",")[0];
            _reg8 = key.split(",")[1];
            _reg6 = (_reg6 + ((((((((((("&killer" + _reg3) + "=") + _reg10) + "&victim") + _reg3) + "=") + _reg8) + "&kills") + _reg3) + "=") + _reg9));
            _reg3 = (_reg3 + 1);
            goto L_01851;
        }
    }
    _reg16 = (_reg16 + Base64.Encode(shuffleMessage(_reg6)));
    _reg17 = _root.createEmptyMovieClip(("serverInfo" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg17.loadVariables(_reg16, "POST");
    _reg17.onEnterFrame = function() {
        if ((this.response != undefined)) {
            this.removeMovieClip();
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
        if ((this.r != undefined)) {
            this.response = _root.decodeMessage(this.r);
            if ((this.response.error == undefined)) {
                _root.scrapyard = this.response.scrapyard;
                urlString = "";
                _reg3 = 0;
            L_00203:
                if ((_reg3 < _root.TANKS)) {
                    if (_root.loginInfo.actualRankedPlayers[_reg3]) {
                        urlString = (urlString + (((("javascript: setScore('" + _root.loginInfo[(("p" + (_reg3 + 1)) + "n")].toLowerCase()) + "-weeklyScore', '(") + this.response[(_root.loginInfo[(("p" + (_reg3 + 1)) + "n")].toLowerCase() + "-wv")]) + ")');"));
                    }
                    _reg3 = (_reg3 + 1);
                    goto L_00203;
                }
                urlString = (urlString + "javascript: setDataUploaded(true);");
                if (((theLink != undefined) && (theLink != ""))) {
                    urlString = (urlString + (("javascript: window.open(\"" + theLink) + "\", \"_self\");"));
                }
                if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00498;
            } else {
                displayErrorSign();
            }
            this.r = undefined;
        }
    };
}
function unlockAchievement(achievementId, user, key) {
    _reg4 = "includes/achievement.php?q=";
    _reg3 = "";
    _reg3 = (_reg3 + ("id=" + achievementId));
    _reg3 = (_reg3 + ("&user=" + user));
    _reg3 = (_reg3 + ("&k=" + key));
    _reg4 = (_reg4 + Base64.Encode(shuffleMessage(_reg3)));
    _reg5 = _root.createEmptyMovieClip(("serverInfo" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg5.loadVariables(("http://www.pixvi.net/" + _reg4), "POST");
    _reg5.onEnterFrame = function() {
        if ((this.response != undefined)) {
            this.removeMovieClip();
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
        if ((this.r != undefined)) {
            this.response = _root.decodeMessage(this.r);
            if ((this.response.error == undefined)) {
                urlString = "";
                urlString = (urlString + (("javascript: achievement_cb('" + Base64.Decode(this.response.box)) + "');"));
                if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00245;
            } else {
                displayErrorSign();
            }
            this.r = undefined;
        }
    };
}
function achievementProgress(achievementId, progress, user, key) {
    _reg4 = "includes/achievement.php?q=";
    _reg3 = "";
    _reg3 = (_reg3 + ("id=" + achievementId));
    _reg3 = (_reg3 + ("&user=" + user));
    _reg3 = (_reg3 + ("&progress=" + progress));
    _reg3 = (_reg3 + ("&k=" + key));
    _reg4 = (_reg4 + Base64.Encode(shuffleMessage(_reg3)));
    _reg5 = _root.createEmptyMovieClip(("serverInfo" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg5.loadVariables(("http://www.pixvi.net/" + _reg4), "POST");
    _reg5.onEnterFrame = function() {
        if ((this.response != undefined)) {
            this.removeMovieClip();
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
        if ((this.r != undefined)) {
            this.response = _root.decodeMessage(this.r);
            if ((this.response.error == undefined)) {
                if ((this.response.unlock != undefined)) {
                    urlString = "";
                    urlString = (urlString + (("javascript: achievement_cb('" + Base64.Decode(this.response.box)) + "');"));
                    if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00271;
                }
            } else {
                displayErrorSign();
            }
            this.r = undefined;
        }
    };
}
function multipleAchievementProgress(achievementIds, progress, user, key) {
    trace(achievementIds);
    _reg4 = "includes/achievement.php?q=";
    _reg3 = "";
    _reg3 = (_reg3 + ("id=" + achievementIds));
    _reg3 = (_reg3 + "&multiple=true");
    _reg3 = (_reg3 + ("&user=" + user));
    _reg3 = (_reg3 + ("&progress=" + progress));
    _reg3 = (_reg3 + ("&k=" + key));
    _reg4 = (_reg4 + Base64.Encode(shuffleMessage(_reg3)));
    _reg5 = _root.createEmptyMovieClip(("serverInfo" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg5.loadVariables(("http://www.pixvi.net/" + _reg4), "POST");
    _reg5.onEnterFrame = function() {
        if ((this.response != undefined)) {
            this.removeMovieClip();
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
        if ((this.r != undefined)) {
            this.response = _root.decodeMessage(this.r);
            if ((this.response.error == undefined)) {
                if ((this.response.unlock != undefined)) {
                    urlString = "";
                    urlString = (urlString + (("javascript: achievement_cb('" + Base64.Decode(this.response.box)) + "');"));
                    if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00271;
                }
            } else {
                displayErrorSign();
            }
            this.r = undefined;
        }
    };
}
DEBUG = false;
VERBOSE = false;
if (DEBUG) {
    var debugMessage = _root.createTextField("debugMessage", _root.getNextHighestDepth(), 0, 0, 400, 200);
    var debugTextFormat = new TextFormat();
    debugTextFormat.color = 16711680;
    debugTextFormat.size = 64;
    debugTextFormat.font = "Arial";
    debugMessage.setNewTextFormat(debugTextFormat);
    debugMessage.text = "DEBUG!";
}
OTHER_HOST = false;
stop();
soundBullet = new Sound(this);
soundBullet.attachSound("soundBullet");
soundClick = new Sound(this);
soundClick.attachSound("load");
soundExplosion = new Sound(this);
soundExplosion.attachSound("explosion5");
soundExplosion2 = new Sound(this);
soundExplosion2.attachSound("explosion3");
soundExplosion3 = new Sound(this);
soundExplosion3.attachSound("soundFragBomb");
soundBounce0 = new Sound(this);
soundBounce0.attachSound("pingpong");
soundBounce1 = new Sound(this);
soundBounce1.attachSound("pingpong2");
soundLaser = new Sound(this);
soundLaser.attachSound("soundLaser");
soundCrate = new Sound(this);
soundCrate.attachSound("crateSpawn");
soundCrateLand = new Sound(this);
soundCrateLand.attachSound("soundCrateLand");
soundFragment = new Sound(this);
soundFragment.attachSound("soundFragment");
soundFragmentHit = new Sound(this);
soundFragmentHit.attachSound("soundFragmentHit");
soundFragmentHit2 = new Sound(this);
soundFragmentHit2.attachSound("soundFragmentHit2");
soundPoof = new Sound(this);
soundPoof.attachSound("soundPoof");
soundGatlingMotor = new Sound(this);
soundGatlingMotor.attachSound("soundGatlingMotor");
soundGatlingMotorStart = new Sound(this);
soundGatlingMotorStart.attachSound("soundGatlingMotorStart");
soundGatlingMotorStop = new Sound(this);
soundGatlingMotorStop.attachSound("soundGatlingMotorStop");
soundGatlingShot = new Sound(this);
soundGatlingShot.attachSound("soundGatlingShot");
soundDeathRayCharge = new Sound(this);
soundDeathRayCharge.attachSound("soundDeathRayCharge");
soundDeathRayFire = new Sound(this);
soundDeathRayFire.attachSound("soundDeathRayFire");
soundHoming = new Sound(this);
soundHoming.attachSound("soundHoming");
soundHoming2 = new Sound(this);
soundHoming2.attachSound("soundHoming2");
soundHoming3 = new Sound(this);
soundHoming3.attachSound("soundHomingFire");
soundMineLand = new Sound(this);
soundMineLand.attachSound("soundMineLand");
soundMineActivate = new Sound(this);
soundMineActivate.attachSound("soundMineActivate");
soundMineArm = new Sound(this);
soundMineArm.attachSound("soundMineArm");
soundMineDetonate = new Sound(this);
soundMineDetonate.attachSound("soundMineDetonateCharge");
soundRemoteSignal = new Sound(this);
soundRemoteSignal.attachSound("soundRemoteSignal");
settingsActiveWeapons = new Array("laser", "frag", "gatling", "homing", "deathRay", "mine", "remote");
settingsMaxBullets = 5;
settingsMaxCrates = 3;
settingsCrateSpawnModifier = 1;
settingsPlayRandomMazes = true;
settingsPlayMyCustomMazes = true;
settingsPlayOtherCustomMazes = false;
settingsUseNewMouseControl = false;
settingsUseSmoothCollision = true;
String.prototype.trim = function() {
    _reg2 = 0;
    _reg3 = (this.length - 1);
L_00039:
    if ((this.charAt(_reg2) == " ")) {
        _reg2 = (_reg2 + 1);
        goto L_00039;
    }
L_00082:
    if ((this.charAt(_reg3) == " ")) {
        _reg3 = (_reg3 - 1);
        goto L_00082;
    }
    return this.substr(_reg2, ((_reg3 - _reg2) + 1));
};
_root.loginInfo = decodeMessage(initCode);
if (DEBUG) {
    _root.loginInfo.alphaTester = 1;
    _root.loginInfo.numUsers = 1;
    randomChoice = Math.random();
    if ((randomChoice > 0.66)) {
        _root.loginInfo.p1n = ("bbc" + Math.floor((Math.random() * 100)));
    } else {
        if ((randomChoice > 0.33)) {
            _root.loginInfo.p1n = ("purup" + Math.floor((Math.random() * 100)));
        } else {
            _root.loginInfo.p1n = ("boll" + Math.floor((Math.random() * 100)));
        }
    }
    _root.loginInfo.p1s = 0;
    _root.loginInfo.p1e = 0;
    _root.loginInfo.p1trac = 2500134;
    _root.loginInfo.p1turc = 6710886;
    _root.loginInfo.p1ta = 0;
    _root.loginInfo.p1bara = 0;
    _root.loginInfo.p1fa = 0;
    _root.loginInfo.p1baca = 0;
    _root.loginInfo.p1bad = 0;
}
var myMazesFetcher = new MazeDataFetcher(new Array(_root.loginInfo.p1n, _root.loginInfo.p2n, _root.loginInfo.p3n));
var otherPeoplesMazesFetcher = new MazeDataFetcher(new Array());
var myMenu = new ContextMenu();
myMenu.hideBuiltInItems();
_root.menu = myMenu;
var bigOlFunc = ((((("function dummyExternalInterfaceFunc() { moveFunc = function(e){var isMSIE = /*@cc_on!@*/false;var offsetX = (window.pageXOffset? window.pageXOffset : (document.body.scrollLeft ? document.body.scrollLeft : document.documentElement.scrollLeft - (isMSIE?2:0)));var offsetY = (window.pageYOffset? window.pageYOffset : (document.body.scrollTop ? document.body.scrollTop : document.documentElement.scrollTop - (isMSIE?2:0)));theTankTroubleGame.setMousePos(e.clientX + offsetX - theTankTroubleGameLeft, e.clientY + offsetY - theTankTroubleGameTop);};" + "resizeFunc = function(){ var curleft = curtop = 0; var obj = theTankTroubleGame; if (obj.offsetParent) { do { curleft += obj.offsetLeft; curtop += obj.offsetTop; } while (obj = obj.offsetParent); } theTankTroubleGameLeft = curleft; theTankTroubleGameTop = curtop; };") + "var theTankTroubleGameLeft = 0; var theTankTroubleGameTop = 0; var stupid = (document.addEventListener == null);") + "var theTankTroubleGame = document.getElementById('TankTroubleGame'); if (theTankTroubleGame == null){ theTankTroubleGame = document.getElementsByName('TankTroubleGame')[0]; }") + "if (!stupid) { document.addEventListener('mousemove', moveFunc, false); window.addEventListener('resize', resizeFunc, false); }else{ document.attachEvent('onmousemove', moveFunc); window.attachEvent('onresize', resizeFunc); } window.onbeforeunload = unloadFunc;") + "resizeFunc(); return 'OK'; }()");
if ((flash.external.ExternalInterface.available && false)) {
    flash.external.ExternalInterface.addCallback("uploadGameStatistics", null, uploadGameStatistics);
    flash.external.ExternalInterface.addCallback("setMousePos", null, setMousePos);
    if ((String(flash.external.ExternalInterface.call(bigOlFunc)) != "null")) goto L_11679;
}
L_11679:
onMouseMove = function() {
    setMousePos(_root._xmouse, _root._ymouse);
};
