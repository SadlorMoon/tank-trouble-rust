// Source: 4399_TankTroublev40.swf | DefineSprite 'fragbombfragment' (cid=219, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (active) {
        i = 0;
    L_00046:
        if ((i < _root.FRAGHITCHECKINTERVALS)) {
            x = (x + xSpeed);
            y = (y + ySpeed);
            _x = x;
            _y = y;
            if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                if (_root.soundOn) {
                    if ((Math.random() > 0.5)) {
                        _root.soundFragmentHit.start();
                    } else {
                        _root.soundFragmentHit2.start();
                    }
                }
                active = false;
                i = _root.FRAGHITCHECKINTERVALS;
            }
            i = (i + 1);
            goto L_00046;
        }
        _x = x;
        _y = y;
        _rotation = (_rotation + rotSpeed);
        var i = 0;
    L_00399:
        if ((i < _root.TANKS)) {
            if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)], {x: 0, y: 0}))) {
                _root.registerHit(owner, _root.game[("tank" + i)]);
                _root.destroyTank(i);
                this.removeMovieClip();
            }
            i = (i + 1);
            goto L_00399;
        }
    } else {
        _alpha = (_alpha - 5);
        if ((_alpha <= 0)) {
            this.removeMovieClip();
        }
    }
};
