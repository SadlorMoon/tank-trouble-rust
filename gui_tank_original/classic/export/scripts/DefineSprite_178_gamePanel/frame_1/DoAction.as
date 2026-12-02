playerNamesArray = new Array();
initialX = _X;
initialY = _Y;
initialRot = _rotation;
initialAlpha = _alpha;
x = _X;
y = _Y;
rot = _rotation;
scale = _xscale;
alpha = _alpha;
targetX = _X;
targetY = _Y;
targetRot = _rotation;
targetAlpha = _alpha;
animTime = Math.random() * 3.14;
lockAnimTime = Math.random() * 3.14;
jiggleLockFrameCount = 0;
slowScaleCount = 10;
remove = false;
helpInitialY = - help._height;
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
help._visible = true;
lockInitialRot = lock._rotation;
lockInitialScale = lock._xscale;
lockRot = lock._rotation;
lockScale = lock._xscale;
lockTargetRot = lock._rotation;
lockTargetScale = lock._xscale;
onEnterFrame = function()
{
   animTime += 0.075;
   lockAnimTime += 0.075;
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked && !remove)
   {
      this.swapDepths(_root.getNextHighestDepth());
      targetX = initialX;
      targetY = initialY;
      targetRot = initialRot;
      if(mouseDown)
      {
         targetScale = initialScale + 20;
      }
      else
      {
         targetScale = initialScale + 30;
      }
      button.gotoAndStop(buttonIndex + 1);
   }
   else if(!remove)
   {
      targetX = initialX + Math.sin(animTime * 0.77) * 2.5;
      targetY = initialY + Math.cos(animTime * 0.37) * 2.5;
      targetRot = initialRot + Math.sin(animTime * 0.47) * 2.5;
      targetScale = initialScale + Math.cos(animTime * 0.27) * 2.5;
      button.gotoAndStop(buttonIndex);
   }
   else if(remove)
   {
      targetScale = 0;
      slowScaleCount = 1;
      button.gotoAndStop(buttonIndex);
   }
   if(mouseAbove)
   {
      if(helpDelay > 0)
      {
         helpDelay--;
      }
      if(helpDelay == 0)
      {
         helpTargetY = 0;
      }
   }
   else
   {
      if(!locked)
      {
         helpDelay = 5;
      }
      else
      {
         helpDelay = 0;
      }
      helpTargetY = helpInitialY;
   }
   x += (targetX - x) * 0.7;
   y += (targetY - y) * 0.7;
   rot += (targetRot - rot) * 0.7;
   if(slowScaleCount > 0)
   {
      slowScaleCount--;
      scale += (targetScale - scale) * 0.5;
   }
   else
   {
      scale += (targetScale - scale) * 0.9;
   }
   _X = x;
   _Y = y;
   _rotation = rot;
   _xscale = scale;
   _yscale = scale;
   helpY += (helpTargetY - helpY) * 0.7;
   help._y = helpY;
   if(jiggleLock)
   {
      jiggleLock = false;
      jiggleLockFrameCount = 30;
      lockAnimTime = animTime;
   }
   if(jiggleLockFrameCount > 0)
   {
      jiggleLockFrameCount--;
      lockAnimTime += 0.075;
      lockTargetRot = lockInitialRot + Math.sin(lockAnimTime * 2.5) * 32.5;
      lockTargetScale = 75;
   }
   else
   {
      lockTargetRot = lockInitialRot + Math.sin(lockAnimTime * 2.5) * 7.5;
      lockTargetScale = lockInitialScale;
   }
   lockRot += (lockTargetRot - lockRot) * 0.5;
   lockScale += (lockTargetScale - lockScale) * 0.5;
   lock._rotation = lockRot;
   lock._xscale = lockScale;
   lock._yscale = lockScale;
   if(remove && scale <= 1)
   {
      this.removeMovieClip();
   }
};
onMouseDown = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked)
   {
      mouseDown = true;
   }
   else if(mouseAbove)
   {
      jiggleLock = true;
   }
};
onMouseUp = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   var _loc4_;
   var _loc3_;
   var _loc6_;
   var _loc5_;
   if(mouseAbove && !locked && mouseDown)
   {
      if(_root.STATE == 3)
      {
         trace("JOIN GAME: " + this.gameId);
         _loc4_ = new XML();
         _loc3_ = new XMLNode(1,"message");
         _loc3_.attributes.type = "joingame";
         _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
         _loc3_.attributes.id = _loc6_;
         _loc4_.appendChild(_loc3_);
         _loc5_ = new XMLNode(1,"id");
         _loc5_.appendChild(new XMLNode(3,this.gameId));
         _loc3_.appendChild(_loc5_);
         _root.connection.send(_loc4_);
         if(_root.VERBOSE)
         {
            trace("Sending XML: " + _loc4_);
         }
         _root.UNANSWEREDREQUESTS[_loc6_] = "joingame";
         _root.STATE = 6;
         _root.removeGamePanels();
         _root.removeVariousUI();
         _root.insertWaitingIcon("join");
      }
   }
   mouseDown = false;
};
updateInfo = function(gameState)
{
   playerNamesArray = new Array();
   tank0._visible = false;
   tank1._visible = false;
   tank2._visible = false;
   tank3._visible = false;
   activePlayersArray = !gameState.childNodes[2].firstChild.hasChildNodes() ? new Array() : gameState.childNodes[2].firstChild.childNodes;
   queuedPlayersArray = !gameState.childNodes[2].childNodes[1].hasChildNodes() ? new Array() : gameState.childNodes[2].childNodes[1].childNodes;
   var _loc2_ = 0;
   var _loc3_ = 0;
   while(_loc3_ < activePlayersArray.length)
   {
      this["tank" + _loc2_]._visible = true;
      this["tank" + _loc2_].setTurretColor(parseInt(activePlayersArray[_loc3_].childNodes[1].firstChild.nodeValue));
      this["tank" + _loc2_].setTracksColor(parseInt(activePlayersArray[_loc3_].childNodes[2].firstChild.nodeValue));
      this["tank" + _loc2_].setTurretAccessory(parseInt(activePlayersArray[_loc3_].childNodes[3].firstChild.nodeValue));
      this["tank" + _loc2_].setBarrelAccessory(parseInt(activePlayersArray[_loc3_].childNodes[4].firstChild.nodeValue));
      this["tank" + _loc2_].setFrontAccessory(parseInt(activePlayersArray[_loc3_].childNodes[5].firstChild.nodeValue));
      this["tank" + _loc2_].setBackAccessory(parseInt(activePlayersArray[_loc3_].childNodes[6].firstChild.nodeValue));
      this["tank" + _loc2_].setBadge(parseInt(activePlayersArray[_loc3_].childNodes[7].firstChild.nodeValue));
      playerNamesArray.push(activePlayersArray[_loc3_].childNodes[0].firstChild.nodeValue);
      _loc2_ = _loc2_ + 1;
      _loc3_ = _loc3_ + 1;
   }
   _loc3_ = 0;
   while(_loc3_ < queuedPlayersArray.length)
   {
      this["tank" + _loc2_]._visible = true;
      this["tank" + _loc2_].setTurretColor(parseInt(queuedPlayersArray[_loc3_].childNodes[1].firstChild.nodeValue));
      this["tank" + _loc2_].setTracksColor(parseInt(queuedPlayersArray[_loc3_].childNodes[2].firstChild.nodeValue));
      this["tank" + _loc2_].setTurretAccessory(parseInt(queuedPlayersArray[_loc3_].childNodes[3].firstChild.nodeValue));
      this["tank" + _loc2_].setBarrelAccessory(parseInt(queuedPlayersArray[_loc3_].childNodes[4].firstChild.nodeValue));
      this["tank" + _loc2_].setFrontAccessory(parseInt(queuedPlayersArray[_loc3_].childNodes[5].firstChild.nodeValue));
      this["tank" + _loc2_].setBackAccessory(parseInt(queuedPlayersArray[_loc3_].childNodes[6].firstChild.nodeValue));
      this["tank" + _loc2_].setBadge(parseInt(queuedPlayersArray[_loc3_].childNodes[7].firstChild.nodeValue));
      playerNamesArray.push(queuedPlayersArray[_loc3_].childNodes[0].firstChild.nodeValue);
      _loc2_ = _loc2_ + 1;
      _loc3_ = _loc3_ + 1;
   }
   contentText = "";
   _loc3_ = 0;
   while(_loc3_ < playerNamesArray.length)
   {
      contentText += playerNamesArray[_loc3_] + "\n";
      _loc3_ = _loc3_ + 1;
   }
   _loc3_ = playerNamesArray.length;
   while(_loc3_ < 4)
   {
      contentText += "-\n";
      _loc3_ = _loc3_ + 1;
   }
   help.players.text = contentText;
   if(playerNamesArray.length < 4)
   {
      locked = false;
      lock._visible = false;
   }
   else
   {
      locked = true;
      lock._visible = true;
   }
};
updateInfo(initialGameState);
