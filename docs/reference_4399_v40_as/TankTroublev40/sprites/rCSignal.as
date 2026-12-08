// Source: 4399_TankTroublev40.swf | DefineSprite 'rCSignal' (cid=266, frames=1)

// --- Frame 1 ---
function updateSignalPosAndRot() {
    if ((sourceMC._x != undefined)) {
        _x = (sourceMC._x + ((Math.cos((((sourceMC._rotation - 90) * 3.141593) / 180)) * signalOffsetX) * (_root.SCALE / 50)));
        _y = (sourceMC._y + ((Math.sin((((sourceMC._rotation - 90) * 3.141593) / 180)) * signalOffsetX) * (_root.SCALE / 50)));
    }
    if (((sourceMC._x != undefined) && (targetMC._x != undefined))) {
        _reg4 = 0;
        _reg2 = (targetMC._x - sourceMC._x);
        _reg3 = (targetMC._y - sourceMC._y);
        _reg5 = Math.sqrt((Math.pow(_reg2, 2) + Math.pow(_reg3, 2)));
        if ((_reg2 < 0)) {
            if ((_reg3 < 0)) {
                _reg4 = (-3.141593 + Math.atan((_reg3 / _reg2)));
            } else {
                _reg4 = (3.141593 + Math.atan((_reg3 / _reg2)));
            }
        } else {
            if ((_reg2 > 0)) {
                _reg4 = Math.atan((_reg3 / _reg2));
            } else {
                if ((_reg3 < 0)) {
                    _reg4 = -1.570796;
                } else {
                    _reg4 = 1.570796;
                }
            }
        }
        _rotation = ((_reg4 * 180) / 3.141593);
        signalSize = Math.min(_root.REMOTESIGNALSIZE, _reg5);
    }
}
var angleSize = 1.570796;
var signalColors = new Array(signalColor, signalColor, signalColor, signalColor, signalColor, signalColor, signalColor, signalColor, signalColor, signalColor, signalColor);
var signalAlphas = new Array(0, 0, 80, 0, 0, 80, 0, 0, 80, 0, 0);
var signalFractions = new Array(0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 250);
var signalSize = _root.REMOTESIGNALSIZE;
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if ((initialDelay > 0)) {
        initialDelay = (initialDelay - 1);
        return;
    }
    if (((!(owner.alive) || (sourceMC._x == undefined)) || (targetMC._x == undefined))) {
        angleSize = (angleSize - 0.1);
        _alpha = (_alpha - 10);
        if ((_alpha <= 0)) {
            this.removeMovieClip();
        }
    }
    updateSignalPosAndRot();
    clear();
    lineStyle(1, 0, 0);
    if (outgoing) {
        if (((signalFractions[9] > 10) && (signalFractions[9] < 15))) {
            if (_root.soundOn) {
                _root.soundRemoteSignal.start();
            }
        }
        signalFractions[9] = (signalFractions[9] + 5);
        if ((signalFractions[9] > 10)) {
            signalFractions[8] = (signalFractions[8] + 5);
        }
        if ((signalFractions[8] > 10)) {
            signalFractions[7] = (signalFractions[7] + 5);
            signalAlphas[8] = (signalAlphas[8] - 3);
        }
        if ((signalFractions[7] > 20)) {
            signalFractions[6] = (signalFractions[6] + 5);
        }
        if ((signalFractions[6] > 10)) {
            signalFractions[5] = (signalFractions[5] + 5);
        }
        if ((signalFractions[5] > 10)) {
            signalFractions[4] = (signalFractions[4] + 5);
            signalAlphas[5] = (signalAlphas[5] - 3);
        }
        if ((signalFractions[4] > 20)) {
            signalFractions[3] = (signalFractions[3] + 5);
        }
        if ((signalFractions[3] > 10)) {
            signalFractions[2] = (signalFractions[2] + 5);
        }
        if ((signalFractions[2] > 10)) {
            signalFractions[1] = (signalFractions[1] + 5);
            signalAlphas[2] = (signalAlphas[2] - 3);
        }
        if ((signalFractions[1] > 130)) {
            signalFractions[9] = 1;
            signalFractions[8] = 1;
            signalFractions[7] = 1;
            signalFractions[6] = 1;
            signalFractions[5] = 1;
            signalFractions[4] = 1;
            signalFractions[3] = 1;
            signalFractions[2] = 1;
            signalFractions[1] = 1;
            signalAlphas[2] = 80;
            signalAlphas[5] = 80;
            signalAlphas[8] = 80;
        }
    } else {
        signalFractions[1] = Math.max(0, (signalFractions[1] - 5));
        if ((signalFractions[1] < 121)) {
            signalFractions[2] = Math.max(0, (signalFractions[2] - 5));
        }
        if ((signalFractions[2] < 121)) {
            signalFractions[3] = Math.max(0, (signalFractions[3] - 5));
            signalAlphas[2] = Math.min(80, (signalAlphas[2] + 3));
        }
        if ((signalFractions[3] < 111)) {
            signalFractions[4] = Math.max(0, (signalFractions[4] - 5));
        }
        if ((signalFractions[4] < 121)) {
            signalFractions[5] = Math.max(0, (signalFractions[5] - 5));
        }
        if ((signalFractions[5] < 121)) {
            signalFractions[6] = Math.max(0, (signalFractions[6] - 5));
            signalAlphas[5] = Math.min(80, (signalAlphas[5] + 3));
        }
        if ((signalFractions[6] < 111)) {
            signalFractions[7] = Math.max(0, (signalFractions[7] - 5));
        }
        if ((signalFractions[7] < 121)) {
            signalFractions[8] = Math.max(0, (signalFractions[8] - 5));
        }
        if ((signalFractions[8] < 121)) {
            signalFractions[9] = Math.max(0, (signalFractions[9] - 5));
            signalAlphas[8] = Math.min(80, (signalAlphas[8] + 3));
        }
        if ((signalFractions[9] < 1)) {
            signalFractions[9] = 130;
            signalFractions[8] = 130;
            signalFractions[7] = 130;
            signalFractions[6] = 130;
            signalFractions[5] = 130;
            signalFractions[4] = 130;
            signalFractions[3] = 130;
            signalFractions[2] = 130;
            signalFractions[1] = 130;
            signalAlphas[2] = 0;
            signalAlphas[5] = 0;
            signalAlphas[8] = 0;
        }
    }
    beginGradientFill("radial", signalColors, signalAlphas, signalFractions, {matrixType: "box", x: ((-2 * signalSize) * (_root.SCALE / 50)), y: ((-2 * signalSize) * (_root.SCALE / 50)), w: ((4 * signalSize) * (_root.SCALE / 50)), h: ((4 * signalSize) * (_root.SCALE / 50)), r: 0});
    moveTo(0, 0);
    angle = (angleSize / 2);
L_02837:
    if ((angle > ((0 - angleSize) / 2))) {
        lineTo(((Math.cos(angle) * signalSize) * (_root.SCALE / 50)), ((Math.sin(angle) * signalSize) * (_root.SCALE / 50)));
        angle = (angle - 0.2);
        goto L_02837;
    }
    lineTo(((Math.cos(((0 - angleSize) / 2)) * signalSize) * (_root.SCALE / 50)), ((Math.sin(((0 - angleSize) / 2)) * signalSize) * (_root.SCALE / 50)));
    lineTo(0, 0);
    endFill();
};
