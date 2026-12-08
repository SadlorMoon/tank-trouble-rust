// Source: 4399_TankTroublev40.swf | DefineSprite 'settingsPanelDefaultButton' (cid=195, frames=1)

// --- Frame 1 ---
stop();
glowAlpha = 0;
useHandCursor = true;
onRelease = function() {

};
onEnterFrame = function() {
    if (this.hitTest(_root._xmouse, _root._ymouse, true)) {
        glowAlpha = Math.min(1, (glowAlpha + 0.1));
    } else {
        glowAlpha = Math.max(0, (glowAlpha - 0.1));
    }
    _reg4 = 8947967;
    _reg3 = new flash.filters.GlowFilter(_reg4, glowAlpha, 5, 5, 3, 3, false, false);
    this.filters = new Array(_reg3);
};
