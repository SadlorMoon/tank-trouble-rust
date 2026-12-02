onClipEvent(load){
   this.openBox = function()
   {
      this._xscale = 120;
      this._yscale = 120;
      gotoAndStop(2);
   };
   this.closeBox = function()
   {
      this._xscale = 80;
      this._yscale = 80;
      gotoAndStop(1);
   };
   this.colors = new Array(2874995,2874995,2874995,2874995,2874995,2874995,2874995,2874995,2874995);
   gotoAndStop(1);
}
