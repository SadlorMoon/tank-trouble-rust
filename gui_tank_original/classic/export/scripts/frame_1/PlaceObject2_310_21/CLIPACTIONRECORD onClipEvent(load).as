onClipEvent(load){
   if(_root.loginInfo.alphaTester != 1)
   {
      _X = 142;
      _Y = 280;
      _xscale = 80;
      _yscale = 80;
   }
   initialX = _X;
   initialY = _Y;
   initialRot = _rotation;
   initialScale = _xscale;
   x = _X;
   y = _Y;
   rot = _rotation;
   scale = _xscale;
   targetX = _X;
   targetY = _Y;
   targetRot = _rotation;
   targetScale = _xscale;
   animTime = Math.random() * 3.14;
   lockAnimTime = Math.random() * 3.14;
   jiggleLockFrameCount = 0;
   laikaEmoteFrameCount = 0;
   if(_root.loginInfo.numUsers > 0)
   {
      help.gotoAndStop(parseInt(_root.loginInfo.numUsers) + 1);
   }
   else
   {
      help.gotoAndStop(1);
   }
   if(_root.loginInfo.numUsers == undefined || _root.loginInfo.numUsers == 0 || _root.loginInfo.numUsers == 1)
   {
      locked = false;
      lock._visible = false;
   }
   else
   {
      locked = true;
      var labelColor = new Color(button.label);
      labelColor.setRGB(10066329);
   }
   button.gotoAndStop(1);
   helpInitialY = - help._height;
   helpY = helpInitialY;
   helpTargetY = helpInitialY;
   help._y = helpInitialY;
   lockInitialRot = lock._rotation;
   lockInitialScale = lock._xscale;
   lockRot = lock._rotation;
   lockScale = lock._xscale;
   lockTargetRot = lock._rotation;
   lockTargetScale = lock._xscale;
   laikaInitialY = laika._height;
   laikaY = laikaInitialY;
   laikaTargetY = laikaInitialY;
   laika._y = laikaInitialY;
   laika.eyeAnimation = 0;
   laika.headRotationAnimation = 0;
   laika.headBobbingAnimation = 0;
   laika.headY = laika.head._y;
   laika.neckAY = laika.neckA._y;
   laika.neckBY = laika.neckB._y;
   laika.cylinderY = laika.cylinder._y;
   laika.targetHeadRotationAnimation = 0;
   laika.targetHeadBobbingAnimation = 0;
   laika.animationCounter = 0;
   laika.animation = "idle";
   laika.onEnterFrame = function()
   {
      switch(this.animation)
      {
         case "idle":
            this.targetHeadRotationAnimation = 0;
            this.targetHeadBobbingAnimation = this.animationCounter;
            this.head.gotoAndStop(1);
            this.headOutline.gotoAndStop(1);
            break;
         case "growl":
            this.targetHeadRotationAnimation = 1.5707963267948966 + Math.random() * 1;
            this.targetHeadBobbingAnimation = 1.5707963267948966 + Math.random() * 1;
            this.head.gotoAndStop(3);
            this.headOutline.gotoAndStop(3);
            if(this.animationCounter > 4)
            {
               this.idle();
            }
            break;
         case "scoff":
            this.targetHeadRotationAnimation = 1.5707963267948966;
            this.targetHeadBobbingAnimation = 1.5707963267948966 + this.animationCounter * 10;
            this.head.gotoAndStop(2);
            this.headOutline.gotoAndStop(2);
            if(this.animationCounter > 3)
            {
               this.idle();
            }
      }
      this.animationCounter += 0.1;
      if(random(30) == 0)
      {
         this.eyeAnimation = random(3);
      }
      if(this.eyeAnimation > 0)
      {
         this.eyeAnimation = this.eyeAnimation - 1;
         this.head.eye._visible = false;
      }
      else
      {
         this.head.eye._visible = true;
      }
      this.headRotationAnimation += (this.targetHeadRotationAnimation - this.headRotationAnimation) * 0.3;
      this.headBobbingAnimation += (this.targetHeadBobbingAnimation - this.headBobbingAnimation) * 0.3;
      t = Math.sin(this.headRotationAnimation);
      t2 = Math.sin(this.headBobbingAnimation);
      this.head._rotation = 10 * t;
      this.head._y = this.headY + 2 * t2;
      this.headOutline._rotation = this.head._rotation;
      this.headOutline._y = this.head._y;
      this.neckA._rotation = 4 * t;
      this.neckA._y = this.neckAY + 3 * t2;
      this.neckAOutline._rotation = this.neckA._rotation;
      this.neckAOutline._y = this.neckA._y;
      this.neckB._rotation = -2 * t;
      this.neckB._y = this.neckBY + 4 * t2;
      this.neckBOutline._rotation = this.neckB._rotation;
      this.neckBOutline._y = this.neckB._y;
      this.cylinder._rotation = 3 * t;
      this.cylinder._y = this.cylinderY + 4 * t2;
   };
   laika.idle = function()
   {
      this.animation = "idle";
      while(this.targetHeadRotationAnimation > 6.283185307179586)
      {
         this.targetHeadRotationAnimation -= 6.283185307179586;
         this.headRotationAnimation -= 6.283185307179586;
      }
      while(this.targetHeadBobbingAnimation > 6.283185307179586)
      {
         this.targetHeadBobbingAnimation -= 6.283185307179586;
         this.headBobbingAnimation -= 6.283185307179586;
      }
      this.animationCounter = 0;
   };
   laika.growl = function()
   {
      this.animation = "growl";
      while(this.targetHeadRotationAnimation > 6.283185307179586)
      {
         this.targetHeadRotationAnimation -= 6.283185307179586;
         this.headRotationAnimation -= 6.283185307179586;
      }
      while(this.targetHeadBobbingAnimation > 6.283185307179586)
      {
         this.targetHeadBobbingAnimation -= 6.283185307179586;
         this.headBobbingAnimation -= 6.283185307179586;
      }
      this.animationCounter = 0;
   };
   laika.scoff = function()
   {
      this.animation = "scoff";
      while(this.targetHeadRotationAnimation > 6.283185307179586)
      {
         this.targetHeadRotationAnimation -= 6.283185307179586;
         this.headRotationAnimation -= 6.283185307179586;
      }
      while(this.targetHeadBobbingAnimation > 6.283185307179586)
      {
         this.targetHeadBobbingAnimation -= 6.283185307179586;
         this.headBobbingAnimation -= 6.283185307179586;
      }
      this.animationCounter = 0;
   };
}
