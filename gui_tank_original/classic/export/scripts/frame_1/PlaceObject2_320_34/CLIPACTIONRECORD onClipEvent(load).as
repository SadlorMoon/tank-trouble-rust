onClipEvent(load){
   if(_root.loginInfo.alphaTester != 1)
   {
      _X = 356;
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
   if(_root.loginInfo.numUsers > 0)
   {
      help.gotoAndStop(parseInt(_root.loginInfo.numUsers) + 1);
   }
   else
   {
      help.gotoAndStop(1);
   }
   if(_root.loginInfo.numUsers == undefined || _root.loginInfo.numUsers == 0 || _root.loginInfo.numUsers == 2)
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
}
