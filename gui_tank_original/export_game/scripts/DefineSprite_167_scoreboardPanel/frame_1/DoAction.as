onEnterFrame = function()
{
   scaleSpeed += (targetScale - scoreboard._xscale) * 0.8;
   scaleSpeed *= 0.3;
   scoreboard._xscale += scaleSpeed;
   scoreboard._yscale = scoreboard._xscale;
   x += (desiredX - x) * 0.2;
   y += (desiredY - y) * 0.2;
   scoreboard._x = x;
   scoreboard._y = y;
   if(targetScale == 0 && _xscale < 3)
   {
      removeCount--;
      this._visible = false;
   }
   if(removeCount <= 0)
   {
      this.removeMovieClip();
   }
};
updateInfo = function(playerState)
{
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
