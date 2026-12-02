stop();
var j = 0;
while(j < 20)
{
   s = _root.createEmptyMovieClip("smoke-2-" + j,_root.getNextHighestDepth());
   s.lineStyle(12,Math.round(random(4)) * 2236962,20 + random(10));
   s.moveTo(0,0);
   s.lineTo(0,1);
   s.xspeed = (Math.random() * 2 - 1) * 1;
   s.yspeed = (Math.random() * 2 - 1) * 1;
   var point = new flash.geom.Point(70,-3);
   this.localToGlobal(point);
   s.x = point.x + s.xspeed * (random(6) + 2) + (random(2) - 1);
   s.y = point.y + s.yspeed * (random(6) + 2) + (random(2) - 1);
   s._x = s.x;
   s._y = s.y;
   s.onEnterFrame = function()
   {
      this._xscale += 3;
      this._yscale += 3;
      this._alpha -= 4 + Math.random() * 3;
      this.xspeed *= 0.93;
      this.yspeed *= 0.93;
      this.x += this.xspeed;
      this.y += this.yspeed;
      this._x = this.x;
      this._y = this.y;
      if(this._alpha <= 0)
      {
         this.removeMovieClip();
      }
   };
   j++;
}
