// Source: 4399_TankTroublev40.swf | DefineSprite 'gamePanel' (cid=139, frames=1)

// --- Frame 1 ---
playerNamesArray = new Array();
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialAlpha = _alpha;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
alpha = _alpha;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetAlpha = _alpha;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
slowScaleCount = 10;
remove = false;
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
help._visible = true;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;
onEnterFrame = function() {
    animTime = (animTime + 0.075);
    lockAnimTime = (lockAnimTime + 0.075);
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
    if (((mouseAbove && !(locked)) && !(remove))) {
        this.swapDepths(_root.getNextHighestDepth());
        targetX = initialX;
        targetY = initialY;
        targetRot = initialRot;
        if (mouseDown) {
            targetScale = (initialScale + 20);
        } else {
            targetScale = (initialScale + 30);
        }
        button.gotoAndStop((buttonIndex + 1));
    } else {
        if (!(remove)) {
            targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
            targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
            targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
            targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
            button.gotoAndStop(buttonIndex);
        } else {
            if (remove) {
                targetScale = 0;
                slowScaleCount = 1;
                button.gotoAndStop(buttonIndex);
            }
        }
    }
    if (mouseAbove) {
        if ((helpDelay > 0)) {
            helpDelay = (helpDelay - 1);
        }
        if ((helpDelay == 0)) {
            helpTargetY = 0;
        }
    } else {
        if (!(locked)) {
            helpDelay = 5;
        } else {
            helpDelay = 0;
        }
        helpTargetY = helpInitialY;
    }
    x = (x + ((targetX - x) * 0.7));
    y = (y + ((targetY - y) * 0.7));
    rot = (rot + ((targetRot - rot) * 0.7));
    if ((slowScaleCount > 0)) {
        slowScaleCount = (slowScaleCount - 1);
        scale = (scale + ((targetScale - scale) * 0.5));
    } else {
        scale = (scale + ((targetScale - scale) * 0.9));
    }
    _x = x;
    _y = y;
    _rotation = rot;
    _xscale = scale;
    _yscale = scale;
    helpY = (helpY + ((helpTargetY - helpY) * 0.7));
    help._y = helpY;
    if (jiggleLock) {
        jiggleLock = false;
        jiggleLockFrameCount = 30;
        lockAnimTime = animTime;
    }
    if ((jiggleLockFrameCount > 0)) {
        jiggleLockFrameCount = (jiggleLockFrameCount - 1);
        lockAnimTime = (lockAnimTime + 0.075);
        lockTargetRot = (lockInitialRot + (Math.sin((lockAnimTime * 2.5)) * 32.5));
        lockTargetScale = 75;
    } else {
        lockTargetRot = (lockInitialRot + (Math.sin((lockAnimTime * 2.5)) * 7.5));
        lockTargetScale = lockInitialScale;
    }
    lockRot = (lockRot + ((lockTargetRot - lockRot) * 0.5));
    lockScale = (lockScale + ((lockTargetScale - lockScale) * 0.5));
    lock._rotation = lockRot;
    lock._xscale = lockScale;
    lock._yscale = lockScale;
    if ((remove && (scale <= 1))) {
        this.removeMovieClip();
    }
};
onMouseDown = function() {
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
    if ((mouseAbove && !(locked))) {
        mouseDown = true;
    } else {
        if (mouseAbove) {
            jiggleLock = true;
        }
    }
};
onMouseUp = function() {
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
    if (((mouseAbove && !(locked)) && mouseDown)) {
        if ((_root.STATE == 3)) {
            trace(("JOIN GAME: " + this.gameId));
            _reg4 = new XML();
            _reg3 = new XMLNode(1, "message");
            _reg3.attributes.type = "joingame";
            _reg5 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
            _reg3.attributes.id = _reg5;
            _reg4.appendChild(_reg3);
            _reg6 = new XMLNode(1, "id");
            _reg6.appendChild(new XMLNode(3, this.gameId));
            _reg3.appendChild(_reg6);
            _root.connection.send(_reg4);
            if (_root.VERBOSE) {
                trace(("Sending XML: " + _reg4));
            }
            _root.UNANSWEREDREQUESTS[_reg5] = "joingame";
            _root.STATE = 6;
            _root.removeGamePanels();
            _root.removeVariousUI();
            _root.insertWaitingIcon("join");
        }
    }
    mouseDown = false;
};
updateInfo = function(gameState) {
    playerNamesArray = new Array();
    tank0._visible = false;
    tank1._visible = false;
    tank2._visible = false;
    tank3._visible = false;
    activePlayersArray = (!(gameState.childNodes[2].firstChild.hasChildNodes()) ? new Array() : gameState.childNodes[2].firstChild.childNodes);
    queuedPlayersArray = (!(gameState.childNodes[2].childNodes[1].hasChildNodes()) ? new Array() : gameState.childNodes[2].childNodes[1].childNodes);
    _reg2 = 0;
    _reg3 = 0;
L_00316:
    if ((_reg3 < activePlayersArray.length)) {
        this[("tank" + _reg2)]._visible = true;
        this[("tank" + _reg2)].setTurretColor(parseInt(activePlayersArray[_reg3].childNodes[1].firstChild.nodeValue));
        this[("tank" + _reg2)].setTracksColor(parseInt(activePlayersArray[_reg3].childNodes[2].firstChild.nodeValue));
        this[("tank" + _reg2)].setTurretAccessory(parseInt(activePlayersArray[_reg3].childNodes[3].firstChild.nodeValue));
        this[("tank" + _reg2)].setBarrelAccessory(parseInt(activePlayersArray[_reg3].childNodes[4].firstChild.nodeValue));
        this[("tank" + _reg2)].setFrontAccessory(parseInt(activePlayersArray[_reg3].childNodes[5].firstChild.nodeValue));
        this[("tank" + _reg2)].setBackAccessory(parseInt(activePlayersArray[_reg3].childNodes[6].firstChild.nodeValue));
        this[("tank" + _reg2)].setBadge(parseInt(activePlayersArray[_reg3].childNodes[7].firstChild.nodeValue));
        playerNamesArray.push(activePlayersArray[_reg3].childNodes[0].firstChild.nodeValue);
        _reg2 = (_reg2 + 1);
        _reg3 = (_reg3 + 1);
        goto L_00316;
    }
    _reg3 = 0;
L_00972:
    if ((_reg3 < queuedPlayersArray.length)) {
        this[("tank" + _reg2)]._visible = true;
        this[("tank" + _reg2)].setTurretColor(parseInt(queuedPlayersArray[_reg3].childNodes[1].firstChild.nodeValue));
        this[("tank" + _reg2)].setTracksColor(parseInt(queuedPlayersArray[_reg3].childNodes[2].firstChild.nodeValue));
        this[("tank" + _reg2)].setTurretAccessory(parseInt(queuedPlayersArray[_reg3].childNodes[3].firstChild.nodeValue));
        this[("tank" + _reg2)].setBarrelAccessory(parseInt(queuedPlayersArray[_reg3].childNodes[4].firstChild.nodeValue));
        this[("tank" + _reg2)].setFrontAccessory(parseInt(queuedPlayersArray[_reg3].childNodes[5].firstChild.nodeValue));
        this[("tank" + _reg2)].setBackAccessory(parseInt(queuedPlayersArray[_reg3].childNodes[6].firstChild.nodeValue));
        this[("tank" + _reg2)].setBadge(parseInt(queuedPlayersArray[_reg3].childNodes[7].firstChild.nodeValue));
        playerNamesArray.push(queuedPlayersArray[_reg3].childNodes[0].firstChild.nodeValue);
        _reg2 = (_reg2 + 1);
        _reg3 = (_reg3 + 1);
        goto L_00972;
    }
    contentText = "";
    _reg3 = 0;
L_01636:
    if ((_reg3 < playerNamesArray.length)) {
        contentText = (contentText + (playerNamesArray[_reg3] + "\n"));
        _reg3 = (_reg3 + 1);
        goto L_01636;
    }
    _reg3 = playerNamesArray.length;
L_01718:
    if ((_reg3 < 4)) {
        contentText = (contentText + "-\n");
        _reg3 = (_reg3 + 1);
        goto L_01718;
    }
    help.players.text = contentText;
    if ((playerNamesArray.length < 4)) {
        locked = false;
        lock._visible = false;
    } else {
        locked = true;
        lock._visible = true;
    }
};
updateInfo(initialGameState);
