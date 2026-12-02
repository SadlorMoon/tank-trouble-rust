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
   this.colors = new Array(4206989,7891396,4206989,7891396,4206989,7891396,4206989,7891396,4206989);
   gotoAndStop(1);
}
