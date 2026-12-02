function showAccessoryBox(box)
{
   i = 1;
   while(i <= _root.accessoryBox1._totalframes)
   {
      _root["accessoryBox" + i].accessoryBox.gotoAndStop(1);
      i++;
   }
   _root["accessoryBox" + box].accessoryBox.gotoAndStop(2);
   accessories.removeMovieClip();
   _root.createEmptyMovieClip("accessories",_root.getNextHighestDepth());
   accessories._y = 120;
   ty = 0;
   i = 0;
   var _loc0_;
   var _loc3_;
   while(i <= 4)
   {
      tx = 0;
      ty += 60;
      switch(i)
      {
         case BADGE:
            t = "badge";
            break;
         case BARREL:
            t = "barrelAccessory";
            break;
         case FRONT:
            t = "frontAccessory";
            break;
         case TURRET:
            t = "turretAccessory";
            break;
         case BACK:
            t = "backAccessory";
      }
      ii = 1;
      do
      {
         m = _root.accessories.createEmptyMovieClip(t + ii,_root.accessories.getNextHighestDepth());
         n = m.attachMovie(t,"accessory",m.getNextHighestDepth());
         f = n._totalframes;
         if(accessoryBoxes[i][ii] == box)
         {
            var _temp_2 = m;
            var _temp_1 = "_x";
            tx += 60;
            _temp_2[_temp_1] = _loc0_;
            m._y = ty;
            m.beginFill(0,5);
            m.moveTo(-25,-25);
            m.lineTo(25,-25);
            m.lineTo(25,25);
            m.lineTo(-25,25);
            m.endFill();
            m.functionReference = t;
            m.functionValue = ii;
            m.onMouseDown = function()
            {
               if(this.hitTest(_root._xmouse,_root._ymouse))
               {
                  _root.tank1["set" + this.functionReference.slice(0,1).toUpperCase() + this.functionReference.slice(1)](this.functionValue);
                  _root.tank2["set" + this.functionReference.slice(0,1).toUpperCase() + this.functionReference.slice(1)](this.functionValue);
                  _root.tank3["set" + this.functionReference.slice(0,1).toUpperCase() + this.functionReference.slice(1)](this.functionValue);
               }
            };
            n.gotoAndStop(ii);
            _loc3_ = n.getBounds(n);
            n._x = - _loc3_.xMin - n._width / 2;
            n._y = - _loc3_.yMin - n._height / 2;
            n.filters = [myGlowFilter];
         }
         else
         {
            m.removeMovieClip();
         }
         ii++;
      }
      while(ii <= f);
      i++;
   }
}
testBackground._visible = false;
BADGE = 0;
BARREL = 1;
FRONT = 2;
TURRET = 3;
BACK = 4;
STANDARD = 1;
STAR = 2;
HALLOWEEN = 3;
CHRISTMAS = 4;
accessoryBoxes = new Array([],[],[],[],[]);
accessoryBoxes[BARREL][1] = STANDARD;
accessoryBoxes[BARREL][2] = STANDARD;
accessoryBoxes[BARREL][3] = STANDARD;
accessoryBoxes[BARREL][4] = STANDARD;
accessoryBoxes[BARREL][13] = HALLOWEEN;
accessoryBoxes[BARREL][14] = HALLOWEEN;
accessoryBoxes[BARREL][15] = HALLOWEEN;
accessoryBoxes[BARREL][16] = HALLOWEEN;
accessoryBoxes[BARREL][17] = HALLOWEEN;
accessoryBoxes[BARREL][18] = HALLOWEEN;
accessoryBoxes[BARREL][19] = HALLOWEEN;
accessoryBoxes[BARREL][20] = CHRISTMAS;
accessoryBoxes[BARREL][21] = CHRISTMAS;
accessoryBoxes[BARREL][22] = CHRISTMAS;
accessoryBoxes[BARREL][23] = CHRISTMAS;
accessoryBoxes[BARREL][24] = CHRISTMAS;
accessoryBoxes[BARREL][25] = CHRISTMAS;
accessoryBoxes[FRONT][1] = STANDARD;
accessoryBoxes[FRONT][2] = STANDARD;
accessoryBoxes[FRONT][3] = STANDARD;
accessoryBoxes[FRONT][4] = STANDARD;
accessoryBoxes[FRONT][5] = STAR;
accessoryBoxes[FRONT][6] = STAR;
accessoryBoxes[FRONT][7] = STAR;
accessoryBoxes[FRONT][13] = HALLOWEEN;
accessoryBoxes[FRONT][14] = HALLOWEEN;
accessoryBoxes[FRONT][15] = HALLOWEEN;
accessoryBoxes[FRONT][16] = HALLOWEEN;
accessoryBoxes[FRONT][17] = HALLOWEEN;
accessoryBoxes[FRONT][18] = HALLOWEEN;
accessoryBoxes[FRONT][19] = HALLOWEEN;
accessoryBoxes[FRONT][20] = CHRISTMAS;
accessoryBoxes[FRONT][21] = CHRISTMAS;
accessoryBoxes[FRONT][22] = CHRISTMAS;
accessoryBoxes[FRONT][23] = CHRISTMAS;
accessoryBoxes[FRONT][24] = CHRISTMAS;
accessoryBoxes[FRONT][25] = CHRISTMAS;
accessoryBoxes[FRONT][26] = CHRISTMAS;
accessoryBoxes[TURRET][1] = STANDARD;
accessoryBoxes[TURRET][2] = STANDARD;
accessoryBoxes[TURRET][3] = STANDARD;
accessoryBoxes[TURRET][4] = STANDARD;
accessoryBoxes[TURRET][5] = STAR;
accessoryBoxes[TURRET][6] = STAR;
accessoryBoxes[TURRET][7] = STAR;
accessoryBoxes[TURRET][8] = STAR;
accessoryBoxes[TURRET][9] = STAR;
accessoryBoxes[TURRET][10] = STAR;
accessoryBoxes[TURRET][13] = HALLOWEEN;
accessoryBoxes[TURRET][14] = HALLOWEEN;
accessoryBoxes[TURRET][15] = HALLOWEEN;
accessoryBoxes[TURRET][16] = HALLOWEEN;
accessoryBoxes[TURRET][17] = HALLOWEEN;
accessoryBoxes[TURRET][18] = HALLOWEEN;
accessoryBoxes[TURRET][19] = HALLOWEEN;
accessoryBoxes[TURRET][20] = CHRISTMAS;
accessoryBoxes[TURRET][21] = CHRISTMAS;
accessoryBoxes[TURRET][22] = CHRISTMAS;
accessoryBoxes[TURRET][23] = CHRISTMAS;
accessoryBoxes[TURRET][24] = CHRISTMAS;
accessoryBoxes[TURRET][25] = CHRISTMAS;
accessoryBoxes[BACK][1] = STANDARD;
accessoryBoxes[BACK][2] = STANDARD;
accessoryBoxes[BACK][3] = STANDARD;
accessoryBoxes[BACK][4] = STANDARD;
accessoryBoxes[BACK][5] = STAR;
accessoryBoxes[BACK][6] = STAR;
accessoryBoxes[BACK][13] = HALLOWEEN;
accessoryBoxes[BACK][14] = HALLOWEEN;
accessoryBoxes[BACK][15] = HALLOWEEN;
accessoryBoxes[BACK][16] = HALLOWEEN;
accessoryBoxes[BACK][17] = HALLOWEEN;
accessoryBoxes[BACK][18] = HALLOWEEN;
accessoryBoxes[BACK][19] = HALLOWEEN;
accessoryBoxes[BACK][20] = CHRISTMAS;
accessoryBoxes[BACK][21] = CHRISTMAS;
accessoryBoxes[BACK][22] = CHRISTMAS;
accessoryBoxes[BACK][23] = CHRISTMAS;
accessoryBoxes[BACK][24] = CHRISTMAS;
accessoryBoxes[BACK][25] = CHRISTMAS;
tank1._x = 120;
tank1._y = 140;
tank1._xscale = 100;
tank1._yscale = 100;
_root.attachMovie("tank","tank2",_root.getNextHighestDepth());
tank2._x = 300;
tank2._y = 145;
tank2._xscale = 200;
tank2._yscale = 200;
_root.attachMovie("tank","tank3",_root.getNextHighestDepth());
tank3._x = 540;
tank3._y = 150;
tank3._xscale = 300;
tank3._yscale = 300;
var myGlowFilter = new flash.filters.GlowFilter(0,1,3,3,7,1,false,false);
i = 0;
while(true)
{
   i++;
   t = _root.attachMovie("accessoryBoxes","accessoryBox" + i,_root.getNextHighestDepth());
   t.gotoAndStop(i);
   t.accessoryBox.stop();
   t._xscale = t._yscale = 30;
   t._x = 100 * i;
   t._y = 540;
   t.box = i;
}
§§push(t);
§§push("onMouseDown");
function()
{
   if(this.hitTest(_root._xmouse,_root._ymouse,true))
   {
      showAccessoryBox(this.box);
   }
}
do
{
   §§pop()[§§pop()] = §§pop();
}
while(t._totalframes > i);
showAccessoryBox();
