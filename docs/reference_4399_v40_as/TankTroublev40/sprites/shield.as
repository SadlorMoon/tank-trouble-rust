// Source: 4399_TankTroublev40.swf | DefineSprite 'shield' (cid=270, frames=1)

// --- Frame 1 ---
function repulseBullet(bullet) {
    _reg5 = {x: bullet.x, y: bullet.y};
    _root.game.localToGlobal(_reg5);
    if ((hitTest(_reg5.x, _reg5.y, true) && (targetSize > 0))) {
        _reg3 = {x: (_x - bullet.x), y: (_y - bullet.y)};
        _reg7 = ((_reg3.x * bullet.xSpeed) + (_reg3.y * bullet.ySpeed));
        if ((_reg7 > 0)) {
            bullet.xSpeed = (0 - bullet.xSpeed);
            bullet.ySpeed = (0 - bullet.ySpeed);
            _reg4 = {x: _reg3.y, y: (0 - _reg3.x)};
            _reg8 = ((_reg4.x * _reg4.x) + (_reg4.y * _reg4.y));
            _reg6 = (((bullet.xSpeed * _reg4.x) + (bullet.ySpeed * _reg4.y)) / _reg8);
            bullet.xSpeed = (bullet.xSpeed - ((2 * _reg4.x) * _reg6));
            bullet.ySpeed = (bullet.ySpeed - ((2 * _reg4.y) * _reg6));
            targetSize = (targetSize - 10);
            layers[hitCount].x = (0 - _reg3.x);
            layers[hitCount].y = (0 - _reg3.y);
            hitCount = (hitCount + 1);
            shieldGraphic.impact((_x - _reg3.x), (_y - _reg3.y), hitCount);
        }
    }
}
var shieldGraphic = _root.game.mazebg.attachMovie("shieldGraphic", ("shieldGraphic-" + _root.game.mazebg.getNextHighestDepth()), _root.game.mazebg.getNextHighestDepth());
shieldGraphic.owner = owner;
shieldGraphic.shield = this;
var size = 0;
var waveColors = new Array(16777215, 16777215, 16777215, 16777215, 16777215);
var waveAlphas = new Array(0, 0, 80, 0, 0);
var waveFractions = new Array(0, 1, 2, 3, 250);
var layerColors = new Array(shieldColor, shieldColor, shieldColor, shieldColor, shieldColor);
var layerAlphas = new Array(0, 0, 70, 30, 30);
var layers = new Array();
var hitCount = 0;
var outside = ((2 * _root.SHIELDSIZE) * (_root.SCALE / 50));
layers.push({x: outside, y: outside, fractions: new Array(0, 1, 2, 3, 250)});
layers.push({x: outside, y: outside, fractions: new Array(0, 1, 2, 3, 250)});
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (!(owner.alive)) {
        owner.equipment = undefined;
        owner.currentEquipment = "";
        this.removeMovieClip();
    }
    clear();
    lineStyle((size * (_root.SCALE / 50)));
    _reg3 = 0;
L_00152:
    if ((_reg3 < layers.length)) {
        if ((_reg3 < hitCount)) {
            if ((layers[_reg3].fractions[1] <= 140)) {
                layers[_reg3].fractions[3] = (layers[_reg3].fractions[3] + 15);
                if ((layers[_reg3].fractions[3] > 18)) {
                    layers[_reg3].fractions[2] = (layers[_reg3].fractions[2] + 15);
                }
                if ((layers[_reg3].fractions[2] > 17)) {
                    layers[_reg3].fractions[1] = (layers[_reg3].fractions[1] + 15);
                }
            }
        }
        lineGradientStyle("radial", layerColors, layerAlphas, layers[_reg3].fractions, {matrixType: "box", x: (((-2 * _root.SHIELDSIZE) * (_root.SCALE / 50)) + layers[_reg3].x), y: (((-2 * _root.SHIELDSIZE) * (_root.SCALE / 50)) + layers[_reg3].y), w: ((4 * _root.SHIELDSIZE) * (_root.SCALE / 50)), h: ((4 * _root.SHIELDSIZE) * (_root.SCALE / 50)), r: 0});
        moveTo(0, 0);
        lineTo(1, 0);
        _reg3 = (_reg3 + 1);
        goto L_00152;
    }
    waveFractions[3] = (waveFractions[3] + 2);
    if ((waveFractions[3] > 15)) {
        waveFractions[2] = (waveFractions[2] + 2);
    }
    if ((waveFractions[2] > 15)) {
        waveFractions[1] = (waveFractions[1] + 2);
    }
    if ((waveFractions[1] > 60)) {
        waveFractions[3] = 3;
        waveFractions[2] = 2;
        waveFractions[1] = 1;
    }
    lineGradientStyle("radial", waveColors, waveAlphas, waveFractions, {matrixType: "box", x: ((-2 * _root.SHIELDSIZE) * (_root.SCALE / 50)), y: ((-2 * _root.SHIELDSIZE) * (_root.SCALE / 50)), w: ((4 * _root.SHIELDSIZE) * (_root.SCALE / 50)), h: ((4 * _root.SHIELDSIZE) * (_root.SCALE / 50)), r: 0});
    moveTo(0, 0);
    lineTo(1, 0);
    if ((hitCount >= 2)) {
        targetSize = 0;
        waveAlphas[2] = Math.max((waveAlphas[2] - 10), 0);
    }
    if ((targetSize > size)) {
        size = (size + 2);
    }
    if ((targetSize < size)) {
        size = (size - 2);
    }
    if ((targetSize == 0)) {
        size = (size - 2);
    }
    if ((size <= 0)) {
        owner.equipment = undefined;
        owner.currentEquipment = "";
        this.removeMovieClip();
    }
};
