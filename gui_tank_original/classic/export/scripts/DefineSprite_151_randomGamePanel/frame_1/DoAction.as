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
slowScaleCount = 10;
remove = false;
helpInitialY = - help._height;
helpY = helpInitialY;
helpTargetY = helpInitialY;
help._y = helpInitialY;
help._visible = true;
questionInitialRot = question._rotation;
questionInitialScale = question._xscale;
questionRot = question._rotation;
questionScale = question._xscale;
questionTargetRot = question._rotation;
questionTargetScale = question._xscale;
onEnterFrame = function()
{
   animTime += 0.075;
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !remove)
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
      helpDelay = 5;
      helpTargetY = helpInitialY;
   }
   questionTargetRot = questionInitialRot + Math.sin(animTime * 1.77) * 10.5;
   questionTargetScale = questionInitialScale + Math.cos(animTime * 1.07) * 5.5;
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
   questionRot += (questionTargetRot - questionRot) * 0.7;
   questionScale += (questionTargetScale - questionScale) * 0.5;
   question._rotation = questionRot;
   question._xscale = questionScale;
   question._yscale = questionScale;
   if(remove && scale <= 1)
   {
      this.removeMovieClip();
   }
};
onMouseDown = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove)
   {
      mouseDown = true;
   }
};
onMouseUp = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   var _loc2_;
   var _loc3_;
   var _loc4_;
   if(mouseAbove && mouseDown)
   {
      if(_root.STATE == 3)
      {
         trace("JOIN RANDOM GAME");
         _loc2_ = new XML();
         _loc3_ = new XMLNode(1,"message");
         _loc3_.attributes.type = "joinrandomgame";
         _loc4_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
         _loc3_.attributes.id = _loc4_;
         _loc2_.appendChild(_loc3_);
         _root.connection.send(_loc2_);
         if(_root.VERBOSE)
         {
            trace("Sending XML: " + _loc2_);
         }
         _root.UNANSWEREDREQUESTS[_loc4_] = "joinrandomgame";
         _root.STATE = 6;
         _root.removeGamePanels();
         _root.removeVariousUI();
         _root.insertWaitingIcon("join");
      }
   }
   mouseDown = false;
};
