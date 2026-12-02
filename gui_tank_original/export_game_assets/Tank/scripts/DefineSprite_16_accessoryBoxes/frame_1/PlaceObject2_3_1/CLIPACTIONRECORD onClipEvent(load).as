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
   this.colors = new Array(33023,8388863,16733678,16715776,8404992,16744448,16776960,10878723,65280);
   gotoAndStop(1);
}
