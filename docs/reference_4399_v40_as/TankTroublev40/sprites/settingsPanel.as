// Source: 4399_TankTroublev40.swf | DefineSprite 'settingsPanel' (cid=200, frames=1)

// --- Frame 1 ---
targetScale = 100;
scaleSpeed = 0;
removeCount = _root.NUMBEROFFRAMESBEFORERESET;
onEnterFrame = function() {
    scaleSpeed = (scaleSpeed + ((targetScale - _xscale) * 2));
    scaleSpeed = (scaleSpeed * 0.2);
    _xscale = (_xscale + scaleSpeed);
    _yscale = _xscale;
    if (((!(randomMazeSlider.activate) && !(myOwnMazeSlider.activate)) && !(othersMazeSlider.activate))) {
        randomMazeSlider.activate = true;
    }
    if (_root.AIEnabled) {
        if (fragSlider.activate) {
            fragSlider.activate = false;
        }
        if (gatlingSlider.activate) {
            gatlingSlider.activate = false;
        }
        if (homingSlider.activate) {
            homingSlider.activate = false;
        }
        if (deathRaySlider.activate) {
            deathRaySlider.activate = false;
        }
        if (mineSlider.activate) {
            mineSlider.activate = false;
        }
        if (remoteSlider.activate) {
            remoteSlider.activate = false;
        }
    }
    if (((targetScale == 0) && (_xscale < 3))) {
        removeCount = (removeCount - 1);
        this._visible = false;
    }
    if ((removeCount <= 0)) {
        _root.setupBattle();
        this.removeMovieClip();
    }
};

// --- Frame 1 instance=None onClipEvent(mouseUp) ---
if (this.hitTest(_root._xmouse, _root._ymouse, false)) {
    if (_root.AIEnabled) {
        if (_parent.fragSlider.activate) {
            _parent.fragSlider.activate = false;
        }
        if (_parent.gatlingSlider.activate) {
            _parent.gatlingSlider.activate = false;
        }
        if (_parent.homingSlider.activate) {
            _parent.homingSlider.activate = false;
        }
        if (_parent.deathRaySlider.activate) {
            _parent.deathRaySlider.activate = false;
        }
        if (_parent.mineSlider.activate) {
            _parent.mineSlider.activate = false;
        }
        if (_parent.remoteSlider.activate) {
            _parent.remoteSlider.activate = false;
        }
    }
    var newActiveWeapons = new Array();
    if (_parent.laserSlider.activate) {
        newActiveWeapons.push("laser");
    }
    if (_parent.fragSlider.activate) {
        newActiveWeapons.push("frag");
    }
    if (_parent.gatlingSlider.activate) {
        newActiveWeapons.push("gatling");
    }
    if (_parent.homingSlider.activate) {
        newActiveWeapons.push("homing");
    }
    if (_parent.deathRaySlider.activate) {
        newActiveWeapons.push("deathRay");
    }
    if (_parent.mineSlider.activate) {
        newActiveWeapons.push("mine");
    }
    if (_parent.remoteSlider.activate) {
        newActiveWeapons.push("remote");
    }
    _root.settingsActiveWeapons = newActiveWeapons;
    _root.settingsPlayRandomMazes = _parent.randomMazeSlider.activate;
    _root.settingsPlayMyCustomMazes = _parent.myOwnMazeSlider.activate;
    _root.settingsPlayOtherCustomMazes = _parent.othersMazeSlider.activate;
    _root.settingsUseNewMouseControl = _parent.newMouseControlSlider.activate;
    _root.settingsUseSmoothCollision = _parent.smoothCollisionSlider.activate;
    if (!(_parent.wasMouseShowing)) {
        Mouse.hide();
        _root.scopeCross._alpha = 100;
        _root.scopeCircle._alpha = 100;
    }
    _root.frozen = false;
    _parent.targetScale = 0;
}

// --- Frame 1 instance=None onClipEvent(mouseUp) ---
if (this.hitTest(_root._xmouse, _root._ymouse, false)) {
    _parent.laserSlider.activate = true;
    _parent.fragSlider.activate = true;
    _parent.gatlingSlider.activate = true;
    _parent.homingSlider.activate = true;
    _parent.deathRaySlider.activate = true;
    _parent.mineSlider.activate = true;
    _parent.remoteSlider.activate = true;
    _parent.randomMazeSlider.activate = true;
    _parent.myOwnMazeSlider.activate = true;
    _parent.othersMazeSlider.activate = false;
    _parent.newMouseControlSlider.activate = false;
    _parent.smoothCollisionSlider.activate = true;
}
