// Source: 4399_TankTroublev40.swf | DefineSprite 'aimer' (cid=32, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
var linePoints = new Array();
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (!(owner.alive)) {
        this.removeMovieClip();
    }
    clear();
    lineStyle((1 * (_root.SCALE / 50)), aimerColor, 100);
    moveTo(0, 0);
    _x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * _root.SCALE) * 4.5) / 16));
    _y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * _root.SCALE) * 4.5) / 16));
    x = 0;
    y = 0;
    active = _root.AIMERACTIVE;
    xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * _root.AIMERLENGTH) / _root.AIMERHITCHECKINTERVALS) * (_root.SCALE / 50));
    ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * _root.AIMERLENGTH) / _root.AIMERHITCHECKINTERVALS) * (_root.SCALE / 50));
    hit = undefined;
    hitXSpeed = 0;
    hitYSpeed = 0;
    j = 0;
L_00663:
    if ((j < _root.AIMERHITCHECKINTERVALS)) {
        previousX = x;
        previousY = y;
        x = (x + xSpeed);
        y = (y + ySpeed);
        if (hitCheck(_root.game.mazemc, {x: x, y: y})) {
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
        if ((active > 0)) {
            active = (active - 1);
        }
        if (((active == 0) && ((j % 2) == 0))) {
            _reg3 = 0;
        L_01347:
            if ((_reg3 < _root.TANKS)) {
                if ((_root.game[("tank" + _reg3)].alive && hitCheck(_root.game[("tank" + _reg3)], {x: x, y: y}))) {
                    hit = _root.game[("tank" + _reg3)];
                    hitXSpeed = xSpeed;
                    hitYSpeed = ySpeed;
                    j = _root.AIMERHITCHECKINTERVALS;
                }
                _reg3 = (_reg3 + 1);
                goto L_01347;
            }
        }
        if ((Math.random() > 0.7)) {
            lineStyle((3 * (_root.SCALE / 50)), 0, 30);
            lineTo(x, y);
            lineStyle((2 * (_root.SCALE / 50)), aimerColor, 100);
            moveTo(previousX, previousY);
            lineTo(x, y);
        } else {
            moveTo(x, y);
        }
        j = (j + 1);
        goto L_00663;
    }
};
