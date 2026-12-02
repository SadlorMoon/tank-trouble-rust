onClipEvent(enterFrame){
   animTime += 0.075;
   lockAnimTime += 0.075;
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked)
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
      button.gotoAndStop(2);
      if(laikaEmote)
      {
         laikaEmote = false;
         if(Math.random() > 0.5)
         {
            laika.growl();
         }
         else
         {
            laika.scoff();
         }
         laikaEmoteFrameCount = 120 + Math.random() * 120;
      }
      if(laikaEmoteFrameCount > 0)
      {
         laikaEmoteFrameCount--;
      }
      else
      {
         laikaEmote = true;
      }
   }
   else
   {
      targetX = initialX + Math.sin(animTime * 0.77) * 2.5;
      targetY = initialY + Math.cos(animTime * 0.37) * 2.5;
      targetRot = initialRot + Math.sin(animTime * 0.47) * 2.5;
      targetScale = initialScale + Math.cos(animTime * 0.27) * 2.5;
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
         if(!locked)
         {
            laikaTargetY = -42;
         }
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
      if(!locked)
      {
         laikaTargetY = laikaInitialY;
      }
   }
   x += (targetX - x) * 0.7;
   y += (targetY - y) * 0.7;
   rot += (targetRot - rot) * 0.7;
   scale += (targetScale - scale) * 0.9;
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
   laikaY += (laikaTargetY - laikaY) * 0.7;
   laika._y = laikaY;
}
