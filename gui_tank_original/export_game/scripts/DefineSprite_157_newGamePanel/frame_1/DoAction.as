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
bulletHoleDelay = 0;
onEnterFrame = function()
{
   animTime += 0.075;
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,false);
   if(mouseAbove && !remove)
   {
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
      if(button._currentframe < 4)
      {
         if(bulletHoleDelay > 0)
         {
            bulletHoleDelay--;
         }
         if(bulletHoleDelay == 0)
         {
            bulletHoleDelay = 5;
            button.gotoAndStop(button._currentframe + 1);
         }
      }
   }
   else if(!remove)
   {
      targetX = initialX + Math.sin(animTime * 0.77) * 2.5;
      targetY = initialY + Math.cos(animTime * 0.37) * 2.5;
      targetRot = initialRot + Math.sin(animTime * 0.47) * 2.5;
      targetScale = initialScale + Math.cos(animTime * 0.27) * 2.5;
      bulletHoleDelay = 0;
      button.gotoAndStop(1);
   }
   else if(remove)
   {
      targetScale = 0;
      slowScaleCount = 1;
      button.gotoAndStop(1);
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
   if(remove && scale <= 1)
   {
      this.removeMovieClip();
   }
};
onMouseDown = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,false);
   if(mouseAbove)
   {
      mouseDown = true;
   }
};
onMouseUp = function()
{
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,false);
   var _loc3_;
   var _loc2_;
   var _loc4_;
   if(mouseAbove && mouseDown)
   {
      if(_root.STATE == 3)
      {
         trace("CREATE GAME");
         _loc3_ = new XML();
         _loc2_ = new XMLNode(1,"message");
         _loc2_.attributes.type = "creategame";
         _loc4_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
         _loc2_.attributes.id = _loc4_;
         _loc3_.appendChild(_loc2_);
         _root.connection.send(_loc3_);
         if(_root.VERBOSE)
         {
            trace("Sending XML: " + _loc3_);
         }
         _root.UNANSWEREDREQUESTS[_loc4_] = "creategame";
         _root.STATE = 6;
         _root.removeGamePanels();
         _root.removeVariousUI();
         _root.insertWaitingIcon("players");
      }
   }
   mouseDown = false;
};
