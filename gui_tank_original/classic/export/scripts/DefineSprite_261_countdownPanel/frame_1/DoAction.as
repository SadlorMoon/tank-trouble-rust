targetScale = 100;
scale = 100;
scaleSpeed = 0;
removeCount = 5;
scaleCount = 5;
tabEnabled = false;
onEnterFrame = function()
{
   scale += (targetScale - scale) * 0.25;
   scaleCount--;
   if(scaleCount <= 0)
   {
      targetScale = 0;
   }
   _xscale = scale;
   _yscale = _xscale;
   if(targetScale == 0 && _xscale < 3)
   {
      removeCount--;
      this._visible = false;
   }
   if(removeCount <= 0)
   {
      this.removeMovieClip();
   }
};
