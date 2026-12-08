// Source: 4399_TankTroublev40.swf | DefineSprite 'scoreboardPanel' (cid=167, frames=1)

// --- Frame 1 ---
onEnterFrame = function() {
    scaleSpeed = (scaleSpeed + ((targetScale - scoreboard._xscale) * 0.8));
    scaleSpeed = (scaleSpeed * 0.3);
    scoreboard._xscale = (scoreboard._xscale + scaleSpeed);
    scoreboard._yscale = scoreboard._xscale;
    x = (x + ((desiredX - x) * 0.2));
    y = (y + ((desiredY - y) * 0.2));
    scoreboard._x = x;
    scoreboard._y = y;
    if (((targetScale == 0) && (_xscale < 3))) {
        removeCount = (removeCount - 1);
        this._visible = false;
    }
    if ((removeCount <= 0)) {
        this.removeMovieClip();
    }
};
updateInfo = function(playerState) {
    this.scoreboard.username.text = playerState.childNodes[0].firstChild.nodeValue;
    this.scoreboard.tankIcon.setTurretColor(parseInt(playerState.childNodes[1].firstChild.nodeValue));
    this.scoreboard.tankIcon.setTracksColor(parseInt(playerState.childNodes[2].firstChild.nodeValue));
    this.scoreboard.tankIcon.setTurretAccessory(parseInt(playerState.childNodes[3].firstChild.nodeValue));
    this.scoreboard.tankIcon.setBarrelAccessory(parseInt(playerState.childNodes[4].firstChild.nodeValue));
    this.scoreboard.tankIcon.setFrontAccessory(parseInt(playerState.childNodes[5].firstChild.nodeValue));
    this.scoreboard.tankIcon.setBackAccessory(parseInt(playerState.childNodes[6].firstChild.nodeValue));
    this.scoreboard.tankIcon.setBadge(parseInt(playerState.childNodes[7].firstChild.nodeValue));
};
updateInfo(initialPlayerState);
