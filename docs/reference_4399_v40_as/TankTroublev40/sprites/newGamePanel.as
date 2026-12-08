// Source: 4399_TankTroublev40.swf | DefineSprite 'newGamePanel' (cid=157, frames=1)

// --- Frame 1 ---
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
slowScaleCount = 10;
remove = false;
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
help._visible = true;
bulletHoleDelay = 0;
onEnterFrame = function() {
    animTime = (animTime + 0.075);
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, false);
    if ((mouseAbove && !(remove))) {
        targetX = initialX;
        targetY = initialY;
        targetRot = initialRot;
        if (mouseDown) {
            targetScale = (initialScale + 20);
        } else {
            targetScale = (initialScale + 30);
        }
        if ((button._currentframe < 4)) {
            if ((bulletHoleDelay > 0)) {
                bulletHoleDelay = (bulletHoleDelay - 1);
            }
            if ((bulletHoleDelay == 0)) {
                bulletHoleDelay = 5;
                button.gotoAndStop((button._currentframe + 1));
            }
        }
    } else {
        if (!(remove)) {
            targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
            targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
            targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
            targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
            bulletHoleDelay = 0;
            button.gotoAndStop(1);
        } else {
            if (remove) {
                targetScale = 0;
                slowScaleCount = 1;
                button.gotoAndStop(1);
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
        helpDelay = 5;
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
    if ((remove && (scale <= 1))) {
        this.removeMovieClip();
    }
};
onMouseDown = function() {
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, false);
    if (mouseAbove) {
        mouseDown = true;
    }
};
onMouseUp = function() {
    mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, false);
    if ((mouseAbove && mouseDown)) {
        if ((_root.STATE == 3)) {
            trace("CREATE GAME");
            _reg3 = new XML();
            _reg2 = new XMLNode(1, "message");
            _reg2.attributes.type = "creategame";
            _reg4 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
            _reg2.attributes.id = _reg4;
            _reg3.appendChild(_reg2);
            _root.connection.send(_reg3);
            if (_root.VERBOSE) {
                trace(("Sending XML: " + _reg3));
            }
            _root.UNANSWEREDREQUESTS[_reg4] = "creategame";
            _root.STATE = 6;
            _root.removeGamePanels();
            _root.removeVariousUI();
            _root.insertWaitingIcon("players");
        }
    }
    mouseDown = false;
};
