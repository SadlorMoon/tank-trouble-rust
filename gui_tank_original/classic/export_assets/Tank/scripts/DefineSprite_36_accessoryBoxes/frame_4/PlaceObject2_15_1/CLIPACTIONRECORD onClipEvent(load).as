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
   this.colors = new Array(7733248,23808,10485760,37632,12451840,50944,14942208,59648,16711680);
   gotoAndStop(1);
}
