// Frame 1 instance=None onClipEvent(load)
if ((_root.loginInfo.alphaTester != 1)) {
    _visible = false;
}
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialScale = _xscale;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetScale = _xscale;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
if ((_root.loginInfo.numUsers > 0)) {
    help.gotoAndStop((parseInt(_root.loginInfo.numUsers) + 1));
} else {
    help.gotoAndStop(1);
}
if ((_root.loginInfo.numUsers == 1)) {
    locked = false;
    lock._visible = false;
} else {
    locked = true;
    var labelColor = new Color(button.label);
    labelColor.setRGB(10066329);
}
button.gotoAndStop(1);
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;

// Frame 1 instance=None onClipEvent(enterFrame)
if (!(_visible)) {
    return;
}
animTime = (animTime + 0.075);
lockAnimTime = (lockAnimTime + 0.075);
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    targetX = initialX;
    targetY = initialY;
    targetRot = initialRot;
    if (mouseDown) {
        targetScale = (initialScale + 20);
    } else {
        targetScale = (initialScale + 30);
    }
    button.gotoAndStop(2);
} else {
    targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
    targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
    targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
    targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
    button.gotoAndStop(1);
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
scale = (scale + ((targetScale - scale) * 0.9));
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

// Frame 1 instance=None onClipEvent(mouseDown)
if (!(_visible)) {
    return;
}
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    mouseDown = true;
} else {
    if (mouseAbove) {
        jiggleLock = true;
    }
}

// Frame 1 instance=None onClipEvent(mouseUp)
if (!(_visible)) {
    return;
}
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if (((mouseAbove && !(locked)) && mouseDown)) {
    _root.onlinePlay = true;
    _root.gotoAndPlay("controlsLoggedInPlayers");
}
mouseDown = false;

// Frame 1 instance=None onClipEvent(load)
if ((_root.loginInfo.alphaTester != 1)) {
    _xscale = 80;
    _yscale = 80;
}
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialScale = _xscale;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetScale = _xscale;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
if ((_root.loginInfo.numUsers > 0)) {
    help.gotoAndStop((parseInt(_root.loginInfo.numUsers) + 1));
} else {
    help.gotoAndStop(1);
}
if ((((_root.loginInfo.numUsers == undefined) || (_root.loginInfo.numUsers == 0)) || (_root.loginInfo.numUsers == 3))) {
    locked = false;
    lock._visible = false;
} else {
    locked = true;
    var labelColor = new Color(button.label);
    labelColor.setRGB(10066329);
}
button.gotoAndStop(1);
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;

// Frame 1 instance=None onClipEvent(enterFrame)
animTime = (animTime + 0.075);
lockAnimTime = (lockAnimTime + 0.075);
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    targetX = initialX;
    targetY = initialY;
    targetRot = initialRot;
    if (mouseDown) {
        targetScale = (initialScale + 20);
    } else {
        targetScale = (initialScale + 30);
    }
    button.gotoAndStop(2);
} else {
    targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
    targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
    targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
    targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
    button.gotoAndStop(1);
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
scale = (scale + ((targetScale - scale) * 0.9));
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

// Frame 1 instance=None onClipEvent(mouseDown)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    mouseDown = true;
} else {
    if (mouseAbove) {
        jiggleLock = true;
    }
}

// Frame 1 instance=None onClipEvent(mouseUp)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if (((mouseAbove && !(locked)) && mouseDown)) {
    if ((_root.loginInfo.numUsers > 0)) {
        _root.gotoAndPlay("controlsLoggedInPlayers");
    } else {
        _root.gotoAndPlay("mode2");
    }
}
mouseDown = false;

// Frame 1 instance=None onClipEvent(load)
if ((_root.loginInfo.alphaTester != 1)) {
    _x = 142;
    _y = 280;
    _xscale = 80;
    _yscale = 80;
}
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialScale = _xscale;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetScale = _xscale;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
laikaEmoteFrameCount = 0;
if ((_root.loginInfo.numUsers > 0)) {
    help.gotoAndStop((parseInt(_root.loginInfo.numUsers) + 1));
} else {
    help.gotoAndStop(1);
}
if ((((_root.loginInfo.numUsers == undefined) || (_root.loginInfo.numUsers == 0)) || (_root.loginInfo.numUsers == 1))) {
    locked = false;
    lock._visible = false;
} else {
    locked = true;
    var labelColor = new Color(button.label);
    labelColor.setRGB(10066329);
}
button.gotoAndStop(1);
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;
laikaInitialY = laika._height;
laikaY = laikaInitialY;
laikaTargetY = laikaInitialY;
laika._y = laikaInitialY;
laika.eyeAnimation = 0;
laika.headRotationAnimation = 0;
laika.headBobbingAnimation = 0;
laika.headY = laika.head._y;
laika.neckAY = laika.neckA._y;
laika.neckBY = laika.neckB._y;
laika.cylinderY = laika.cylinder._y;
laika.targetHeadRotationAnimation = 0;
laika.targetHeadBobbingAnimation = 0;
laika.animationCounter = 0;
laika.animation = "idle";
laika.onEnterFrame = function() {
    _reg0 = this.animation;
    if ((_reg0 !== "idle")) {
        if ((_reg0 === "growl")) goto L_00139;
        if ((_reg0 === "scoff")) goto L_00325;
    } else {
        this.targetHeadRotationAnimation = 0;
        this.targetHeadBobbingAnimation = this.animationCounter;
        this.head.gotoAndStop(1);
        this.headOutline.gotoAndStop(1);
        goto L_00465;
        this.targetHeadRotationAnimation = (1.570796 + (Math.random() * 1));
        this.targetHeadBobbingAnimation = (1.570796 + (Math.random() * 1));
        this.head.gotoAndStop(3);
        this.headOutline.gotoAndStop(3);
        if ((this.animationCounter > 4)) {
            this.idle();
        }
        goto L_00465;
        this.targetHeadRotationAnimation = 1.570796;
        this.targetHeadBobbingAnimation = (1.570796 + (this.animationCounter * 10));
        this.head.gotoAndStop(2);
        this.headOutline.gotoAndStop(2);
        if ((this.animationCounter > 3)) {
            this.idle();
        }
    }
    this.animationCounter = (this.animationCounter + 0.1);
    if ((random(30) == 0)) {
        this.eyeAnimation = random(3);
    }
    if ((this.eyeAnimation > 0)) {
        this.eyeAnimation = (this.eyeAnimation - 1);
        this.head.eye._visible = false;
    } else {
        this.head.eye._visible = true;
    }
    this.headRotationAnimation = (this.headRotationAnimation + ((this.targetHeadRotationAnimation - this.headRotationAnimation) * 0.3));
    this.headBobbingAnimation = (this.headBobbingAnimation + ((this.targetHeadBobbingAnimation - this.headBobbingAnimation) * 0.3));
    t = Math.sin(this.headRotationAnimation);
    t2 = Math.sin(this.headBobbingAnimation);
    this.head._rotation = (10 * t);
    this.head._y = (this.headY + (2 * t2));
    this.headOutline._rotation = this.head._rotation;
    this.headOutline._y = this.head._y;
    this.neckA._rotation = (4 * t);
    this.neckA._y = (this.neckAY + (3 * t2));
    this.neckAOutline._rotation = this.neckA._rotation;
    this.neckAOutline._y = this.neckA._y;
    this.neckB._rotation = (-2 * t);
    this.neckB._y = (this.neckBY + (4 * t2));
    this.neckBOutline._rotation = this.neckB._rotation;
    this.neckBOutline._y = this.neckB._y;
    this.cylinder._rotation = (3 * t);
    this.cylinder._y = (this.cylinderY + (4 * t2));
};
laika.idle = function() {
    this.animation = "idle";
L_00010:
    if ((this.targetHeadRotationAnimation > 6.283185)) {
        this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
        this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
        goto L_00010;
    }
L_00094:
    if ((this.targetHeadBobbingAnimation > 6.283185)) {
        this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
        this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
        goto L_00094;
    }
    this.animationCounter = 0;
};
laika.growl = function() {
    this.animation = "growl";
L_00010:
    if ((this.targetHeadRotationAnimation > 6.283185)) {
        this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
        this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
        goto L_00010;
    }
L_00094:
    if ((this.targetHeadBobbingAnimation > 6.283185)) {
        this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
        this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
        goto L_00094;
    }
    this.animationCounter = 0;
};
laika.scoff = function() {
    this.animation = "scoff";
L_00010:
    if ((this.targetHeadRotationAnimation > 6.283185)) {
        this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
        this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
        goto L_00010;
    }
L_00094:
    if ((this.targetHeadBobbingAnimation > 6.283185)) {
        this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
        this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
        goto L_00094;
    }
    this.animationCounter = 0;
};

// Frame 1 instance=None onClipEvent(enterFrame)
animTime = (animTime + 0.075);
lockAnimTime = (lockAnimTime + 0.075);
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    targetX = initialX;
    targetY = initialY;
    targetRot = initialRot;
    if (mouseDown) {
        targetScale = (initialScale + 20);
    } else {
        targetScale = (initialScale + 30);
    }
    button.gotoAndStop(2);
    if (laikaEmote) {
        laikaEmote = false;
        if ((Math.random() > 0.5)) {
            laika.growl();
        } else {
            laika.scoff();
        }
        laikaEmoteFrameCount = (120 + (Math.random() * 120));
    }
    if ((laikaEmoteFrameCount > 0)) {
        laikaEmoteFrameCount = (laikaEmoteFrameCount - 1);
    } else {
        laikaEmote = true;
    }
} else {
    targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
    targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
    targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
    targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
    button.gotoAndStop(1);
}
if (mouseAbove) {
    if ((helpDelay > 0)) {
        helpDelay = (helpDelay - 1);
    }
    if ((helpDelay == 0)) {
        helpTargetY = 0;
        if (!(locked)) {
            laikaTargetY = -42;
        }
    }
} else {
    if (!(locked)) {
        helpDelay = 5;
    } else {
        helpDelay = 0;
    }
    helpTargetY = helpInitialY;
    if (!(locked)) {
        laikaTargetY = laikaInitialY;
    }
}
x = (x + ((targetX - x) * 0.7));
y = (y + ((targetY - y) * 0.7));
rot = (rot + ((targetRot - rot) * 0.7));
scale = (scale + ((targetScale - scale) * 0.9));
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
laikaY = (laikaY + ((laikaTargetY - laikaY) * 0.7));
laika._y = laikaY;

// Frame 1 instance=None onClipEvent(mouseDown)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    mouseDown = true;
} else {
    if (mouseAbove) {
        jiggleLock = true;
    }
}

// Frame 1 instance=None onClipEvent(mouseUp)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if (((mouseAbove && !(locked)) && mouseDown)) {
    if ((_root.loginInfo.numUsers > 0)) {
        _root.gotoAndPlay("controlsLoggedInPlayers");
    } else {
        _root.gotoAndPlay("controls1Player");
    }
}
mouseDown = false;

// Frame 1 instance=None onClipEvent(load)
if ((_root.loginInfo.alphaTester != 1)) {
    _x = 356;
    _xscale = 80;
    _yscale = 80;
}
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialScale = _xscale;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetScale = _xscale;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
if ((_root.loginInfo.numUsers > 0)) {
    help.gotoAndStop((parseInt(_root.loginInfo.numUsers) + 1));
} else {
    help.gotoAndStop(1);
}
if ((((_root.loginInfo.numUsers == undefined) || (_root.loginInfo.numUsers == 0)) || (_root.loginInfo.numUsers == 2))) {
    locked = false;
    lock._visible = false;
} else {
    locked = true;
    var labelColor = new Color(button.label);
    labelColor.setRGB(10066329);
}
button.gotoAndStop(1);
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;

// Frame 1 instance=None onClipEvent(enterFrame)
animTime = (animTime + 0.075);
lockAnimTime = (lockAnimTime + 0.075);
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    targetX = initialX;
    targetY = initialY;
    targetRot = initialRot;
    if (mouseDown) {
        targetScale = (initialScale + 20);
    } else {
        targetScale = (initialScale + 30);
    }
    button.gotoAndStop(2);
} else {
    targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
    targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
    targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
    targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
    button.gotoAndStop(1);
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
scale = (scale + ((targetScale - scale) * 0.9));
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

// Frame 1 instance=None onClipEvent(mouseDown)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    mouseDown = true;
} else {
    if (mouseAbove) {
        jiggleLock = true;
    }
}

// Frame 1 instance=None onClipEvent(mouseUp)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if (((mouseAbove && !(locked)) && mouseDown)) {
    if ((_root.loginInfo.numUsers > 0)) {
        _root.gotoAndPlay("controlsLoggedInPlayers");
    } else {
        _root.gotoAndPlay("controls2Player");
    }
}
mouseDown = false;

// Frame 1 instance=None onClipEvent(load)
if ((_root.loginInfo.alphaTester != 1)) {
    _x = 570;
    _y = 280;
    _xscale = 80;
    _yscale = 80;
}
initialX = _x;
initialY = _y;
initialRot = _rotation;
initialScale = _xscale;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
targetScale = _xscale;
animTime = (Math.random() * 3.14);
lockAnimTime = (Math.random() * 3.14);
jiggleLockFrameCount = 0;
if ((_root.loginInfo.numUsers > 0)) {
    help.gotoAndStop((parseInt(_root.loginInfo.numUsers) + 1));
} else {
    help.gotoAndStop(1);
}
if ((((_root.loginInfo.numUsers == undefined) || (_root.loginInfo.numUsers == 0)) || (_root.loginInfo.numUsers == 3))) {
    locked = false;
    lock._visible = false;
} else {
    locked = true;
    var labelColor = new Color(button.label);
    labelColor.setRGB(10066329);
}
button.gotoAndStop(1);
helpInitialY = (0 - help._height);
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;

// Frame 1 instance=None onClipEvent(enterFrame)
animTime = (animTime + 0.075);
lockAnimTime = (lockAnimTime + 0.075);
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    targetX = initialX;
    targetY = initialY;
    targetRot = initialRot;
    if (mouseDown) {
        targetScale = (initialScale + 20);
    } else {
        targetScale = (initialScale + 30);
    }
    button.gotoAndStop(2);
} else {
    targetX = (initialX + (Math.sin((animTime * 0.77)) * 2.5));
    targetY = (initialY + (Math.cos((animTime * 0.37)) * 2.5));
    targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 2.5));
    targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 2.5));
    button.gotoAndStop(1);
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
scale = (scale + ((targetScale - scale) * 0.9));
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

// Frame 1 instance=None onClipEvent(mouseDown)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if ((mouseAbove && !(locked))) {
    mouseDown = true;
} else {
    if (mouseAbove) {
        jiggleLock = true;
    }
}

// Frame 1 instance=None onClipEvent(mouseUp)
mouseAbove = button.hitTest(_root._xmouse, _root._ymouse, true);
if (((mouseAbove && !(locked)) && mouseDown)) {
    if ((_root.loginInfo.numUsers > 0)) {
        _root.gotoAndPlay("controlsLoggedInPlayers");
    } else {
        _root.gotoAndPlay("controls3Player");
    }
}
mouseDown = false;

// Frame 1 instance='sound' onClipEvent(load)
function toggleSound() {
    _root.soundOn = !(_root.soundOn);
    this.gotoAndStop((1 + _root.soundOn));
}
this.soundButton.tabEnabled = false;
_root.soundOn = false;
toggleSound();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleSound();
    }
};
onKeyDown = function() {
    if ((Key.isDown(65) && !(pressedEarlier))) {
        this.toggleSound();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(65))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);

// Frame 1 instance='settings' onClipEvent(load)
function toggleSettingsPanel() {
    _root.settingsPanelRequested = !(_root.settingsPanelRequested);
    this.gotoAndStop((1 + _root.settingsPanelRequested));
}
this.settingsButton.tabEnabled = false;
_root.settingsPanelRequested = true;
toggleSettingsPanel();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleSettingsPanel();
    }
};
onKeyDown = function() {
    if ((Key.isDown(32) && !(pressedEarlier))) {
        this.toggleSettingsPanel();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(32))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);

// Frame 7 instance='player1Controls' onClipEvent(load)
gotoAndStop(2);
playerName.text = "Player 1";
activateText.text = "Press M";

// Frame 19 instance='player2Controls' onClipEvent(load)
gotoAndStop(2);
playerName.text = "Player 2";
activateText.text = "Press M";

// Frame 19 instance='player1Controls' onClipEvent(load)
gotoAndStop(1);
playerName.text = "Player 1";
activateText.text = "Press Q";

// Frame 31 instance='player2Controls' onClipEvent(load)
gotoAndStop(2);
playerName.text = "Player 2";
activateText.text = "Press M";

// Frame 31 instance='player1Controls' onClipEvent(load)
gotoAndStop(1);
playerName.text = "Player 1";
activateText.text = "Press Q";

// Frame 31 instance='player3Controls' onClipEvent(load)
gotoAndStop(3);
playerName.text = "Player 3";
activateText.text = "Press left";

// Frame 43 instance='player2Controls' onClipEvent(load)
gotoAndStop(2);
playerName.text = "Player 2";
activateText.text = "Press M";

// Frame 43 instance='player1Controls' onClipEvent(load)
gotoAndStop(1);
playerName.text = "Player 1";
activateText.text = "Press Q";

// Frame 43 instance='player3Controls' onClipEvent(load)
gotoAndStop(3);
playerName.text = "Player 3";
activateText.text = "Press left";

// Frame 53 instance='sound' onClipEvent(load)
function toggleSound() {
    _root.soundOn = !(_root.soundOn);
    this.gotoAndStop((1 + _root.soundOn));
}
this.soundButton.tabEnabled = false;
_root.soundOn = !(_root.soundOn);
toggleSound();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleSound();
    }
};
onKeyDown = function() {
    if ((Key.isDown(65) && !(pressedEarlier))) {
        this.toggleSound();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(65))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);

// Frame 53 instance='settings' onClipEvent(load)
function toggleSettingsPanel() {
    _root.settingsPanelRequested = !(_root.settingsPanelRequested);
    this.gotoAndStop((1 + _root.settingsPanelRequested));
}
this.settingsButton.tabEnabled = false;
_root.settingsPanelRequested = !(_root.settingsPanelRequested);
toggleSettingsPanel();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleSettingsPanel();
    }
};
onKeyDown = function() {
    if ((Key.isDown(32) && !(pressedEarlier))) {
        this.toggleSettingsPanel();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(32))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);

// Frame 53 instance=None onClipEvent(load)
if (!(OTHER_HOST)) {
    this._visible = false;
} else {
    _reg0 = random(4);
    if ((_reg0 !== 0)) {
        if ((_reg0 === 1)) goto L_00355;
        if ((_reg0 === 2)) goto L_00380;
        if ((_reg0 === 3)) goto L_00405;
    } else {
        this.linkText.text = "Customize your tank at www.TankTrouble.com";
        goto L_00430;
    L_00355:
        this.linkText.text = "Battle online at www.TankTrouble.com";
        goto L_00430;
    L_00380:
        this.linkText.text = "Get achievements at www.TankTrouble.com";
        goto L_00430;
    L_00405:
        this.linkText.text = "Collect cool tankcessories at www.TankTrouble.com";
    }
}
L_00430:

// Frame 57 instance='sound' onClipEvent(load)
function toggleSound() {
    _root.soundOn = !(_root.soundOn);
    this.gotoAndStop((1 + _root.soundOn));
}
this.soundButton.tabEnabled = false;
_root.soundOn = !(_root.soundOn);
toggleSound();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleSound();
    }
};
onKeyDown = function() {
    if ((Key.isDown(65) && !(pressedEarlier))) {
        this.toggleSound();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(65))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);

// Frame 57 instance='leaveGame' onClipEvent(load)
function toggleLeaveGame() {
    _root.leaveGameRequested = !(_root.leaveGameRequested);
    this.gotoAndStop((1 + _root.leaveGameRequested));
}
function update() {
    this.gotoAndStop((1 + _root.leaveGameRequested));
}
this.leaveGameButton.tabEnabled = false;
_root.leaveGameRequested = !(_root.leaveGameRequested);
toggleLeaveGame();
onMouseDown = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        this.toggleLeaveGame();
    }
};
onKeyDown = function() {
    if ((Key.isDown(76) && !(pressedEarlier))) {
        this.toggleLeaveGame();
        pressedEarlier = true;
    }
};
onKeyUp = function() {
    if (!(Key.isDown(76))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);
