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
   this.colors = new Array(14931456,16770631,14205184,16773376,12953409,16777113,12956794,16777011,12293978);
   gotoAndStop(1);
}
