onClipEvent(mouseUp){
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked && mouseDown)
   {
      if(_root.loginInfo.numUsers > 0)
      {
         _root.gotoAndPlay("controlsLoggedInPlayers");
      }
      else
      {
         _root.gotoAndPlay("controls3Player");
      }
   }
   mouseDown = false;
}
