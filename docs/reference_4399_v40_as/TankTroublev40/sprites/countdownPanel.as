// Source: 4399_TankTroublev40.swf | DefineSprite 'countdownPanel' (cid=54, frames=1)

// --- Frame 1 ---
targetScale = 100;
scale = 100;
scaleSpeed = 0;
removeCount = 5;
scaleCount = 5;
tabEnabled = false;
onEnterFrame = function() {
    scale = (scale + ((targetScale - scale) * 0.25));
    scaleCount = (scaleCount - 1);
    if ((scaleCount <= 0)) {
        targetScale = 0;
    }
    _xscale = scale;
    _yscale = _xscale;
    if (((targetScale == 0) && (_xscale < 3))) {
        removeCount = (removeCount - 1);
        this._visible = false;
    }
    if ((removeCount <= 0)) {
        this.removeMovieClip();
    }
};
