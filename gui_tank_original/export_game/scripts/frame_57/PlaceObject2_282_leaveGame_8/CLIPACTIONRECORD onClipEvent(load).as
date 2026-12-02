onClipEvent(load){
   function toggleLeaveGame()
   {
      _root.leaveGameRequested = !_root.leaveGameRequested;
      this.gotoAndStop(1 + _root.leaveGameRequested);
   }
   function update()
   {
      this.gotoAndStop(1 + _root.leaveGameRequested);
   }
   this.leaveGameButton.tabEnabled = false;
   _root.leaveGameRequested = !_root.leaveGameRequested;
   toggleLeaveGame();
   onMouseDown = function()
   {
      if(this.hitTest(_root._xmouse,_root._ymouse,true))
      {
         this.toggleLeaveGame();
      }
   };
   onKeyDown = function()
   {
      if(Key.isDown(76) && !pressedEarlier)
      {
         this.toggleLeaveGame();
         pressedEarlier = true;
      }
   };
   onKeyUp = function()
   {
      if(!Key.isDown(76))
      {
         pressedEarlier = false;
      }
   };
   Key.addListener(this);
}
