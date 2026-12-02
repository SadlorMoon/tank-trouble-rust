onClipEvent(mouseDown){
   if(!_visible)
   {
      return undefined;
   }
   mouseAbove = button.hitTest(_root._xmouse,_root._ymouse,true);
   if(mouseAbove && !locked)
   {
      mouseDown = true;
   }
   else if(mouseAbove)
   {
      jiggleLock = true;
   }
}
