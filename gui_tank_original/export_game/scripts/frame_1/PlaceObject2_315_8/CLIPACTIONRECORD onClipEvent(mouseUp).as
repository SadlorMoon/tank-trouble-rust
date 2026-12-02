onClipEvent(mouseUp){
   if(!_visible)
   {
      return undefined;
   }
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked && mouseDown)
   {
      _root.onlinePlay = true;
      _root.gotoAndPlay("controlsLoggedInPlayers");
   }
   mouseDown = false;
}
