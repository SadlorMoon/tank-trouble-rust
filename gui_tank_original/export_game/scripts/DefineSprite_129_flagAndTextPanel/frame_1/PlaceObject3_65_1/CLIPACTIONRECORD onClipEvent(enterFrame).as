onClipEvent(enterFrame){
   this.hitCheck = this.hitTest(_root._xmouse,_root._ymouse);
   if(!this.hitCheck && this.active)
   {
      if(this.activeCountdown > 0)
      {
         this.activeCountdown--;
      }
      else
      {
         this.active = false;
         var index = 0;
         for($flagAndText in _parent)
         {
            if(_parent[$flagAndText]._name.substr(0,11) == "flagAndText")
            {
               _parent[$flagAndText].remove = true;
               _parent[$flagAndText].delay = index * 2;
               index++;
            }
         }
      }
   }
}
