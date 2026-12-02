function hitCheck(mc, point)
{
   localToGlobal(point);
   if(mc.hitTest(point.x,point.y,true))
   {
      return true;
   }
   return false;
}
function destroy()
{
   if(!owner.mouseTank)
   {
      Key.removeListener(keyListener);
   }
   this.removeMovieClip();
}
var keyLeftDown = false;
var keyRightDown = false;
var keyListener = new Object();
if(!owner.mouseTank)
{
   keyListener.onKeyDown = function()
   {
      if(Key.getCode() == owner.KEYTURNLEFT)
      {
         keyLeftDown = true;
      }
      if(Key.getCode() == owner.KEYTURNRIGHT)
      {
         keyRightDown = true;
      }
   };
   keyListener.onKeyUp = function()
   {
      if(Key.getCode() == owner.KEYTURNLEFT)
      {
         keyLeftDown = false;
      }
      if(Key.getCode() == owner.KEYTURNRIGHT)
      {
         keyRightDown = false;
      }
   };
   Key.addListener(keyListener);
}
onEnterFrame = function()
{
   if(_root.frozen)
   {
      return undefined;
   }
   var _loc6_;
   var _loc7_;
   if(owner.alive)
   {
      if(owner.mouseTank)
      {
         _loc6_ = {x:_root.xMouse,y:_root.yMouse};
         _root.game.mazemc.globalToLocal(_loc6_);
         deltaX = _loc6_.x - _X;
         deltaY = _loc6_.y - _Y;
         _loc7_ = Math.sqrt(Math.pow(deltaX,2) + Math.pow(deltaY,2));
         if(deltaX < 0)
         {
            if(deltaY < 0)
            {
               aimAngle = -3.141592653589793 + Math.atan(deltaY / deltaX);
            }
            else
            {
               aimAngle = 3.141592653589793 + Math.atan(deltaY / deltaX);
            }
         }
         else if(deltaX > 0)
         {
            aimAngle = Math.atan(deltaY / deltaX);
         }
         else if(deltaY < 0)
         {
            aimAngle = -1.5707963267948966;
         }
         else
         {
            aimAngle = 1.5707963267948966;
         }
         _rotation = (aimAngle + 1.5707963267948966) * 180 / 3.141592653589793;
      }
      else
      {
         turnLeft = keyLeftDown;
         turnRight = keyRightDown;
         turnSize = 0;
         if(turnLeft)
         {
            turnSize = - turnSpeed;
         }
         if(turnRight)
         {
            turnSize += turnSpeed;
         }
         _rotation = _rotation + turnSize;
      }
   }
   xSpeed += 0.35 * Math.cos((_rotation - 90) * 3.141592653589793 / 180) * _root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS * (_root.SCALE / 50);
   ySpeed += 0.35 * Math.sin((_rotation - 90) * 3.141592653589793 / 180) * _root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS * (_root.SCALE / 50);
   var _loc3_ = Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
   if(_loc3_ > _root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS * (_root.SCALE / 50))
   {
      xSpeed *= _root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS / _loc3_ * (_root.SCALE / 50);
      ySpeed *= _root.REMOTESPEED / _root.REMOTEHITCHECKINTERVALS / _loc3_ * (_root.SCALE / 50);
   }
   i = 0;
   while(i < _root.REMOTEHITCHECKINTERVALS)
   {
      previousX = x;
      previousY = y;
      x += xSpeed;
      y += ySpeed;
      _X = x;
      _Y = y;
      if(hitCheck(_root.game.mazemc,{x:0,y:0}))
      {
         if(_root.soundOn)
         {
            _root["soundBounce" + random(2)].start();
         }
         x = previousX;
         y = previousY;
         x -= xSpeed;
         y += ySpeed;
         _X = x;
         _Y = y;
         if(hitCheck(_root.game.mazemc,{x:0,y:0}))
         {
            hitOnXInvert = true;
         }
         else
         {
            hitOnXInvert = false;
         }
         x = previousX;
         y = previousY;
         x += xSpeed;
         y -= ySpeed;
         _X = x;
         _Y = y;
         if(hitCheck(_root.game.mazemc,{x:0,y:0}))
         {
            hitOnYInvert = true;
         }
         else
         {
            hitOnYInvert = false;
         }
         if(hitOnXInvert && !hitOnYInvert)
         {
            ySpeed = - ySpeed;
            _rotation = 180 - _rotation;
         }
         else if(hitOnYInvert && !hitOnXInvert)
         {
            xSpeed = - xSpeed;
            _rotation = - _rotation;
         }
         else
         {
            xSpeed = - xSpeed;
            ySpeed = - ySpeed;
            _rotation = _rotation + 180;
         }
         x = previousX;
         y = previousY;
         x += xSpeed;
         y += ySpeed;
      }
      i++;
   }
   _X = x;
   _Y = y;
   var i = 0;
   var _loc4_;
   while(i < _root.REMOTESMOKECLOUDS)
   {
      _loc4_ = _root.game.getNextHighestDepth();
      _root.game.createEmptyMovieClip("remoteSmoke-" + _loc4_,_root.game.getNextHighestDepth());
      s = _root.game["remoteSmoke-" + _loc4_];
      if(homing && Math.random() > 0.5)
      {
         s.lineStyle(4 * (_root.SCALE / 50),targetColor,20);
      }
      else
      {
         s.lineStyle(4 * (_root.SCALE / 50),Math.round(random(4) + 6) * 1118481,20);
      }
      s.moveTo(0,0);
      s.lineTo(0,1);
      s.xspeed = - this.xSpeed + (Math.random() - 0.5) * (_root.SCALE / 50);
      s.yspeed = - this.ySpeed + (Math.random() - 0.5) * (_root.SCALE / 50);
      _loc3_ = Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
      if(isNaN(_loc3_))
      {
         _loc3_ = 1;
      }
      s.x = this._x + (-8 * this.xSpeed / _loc3_ + (5 * Math.random() - 2.5)) * (_root.SCALE / 50);
      s.y = this._y + (-8 * this.ySpeed / _loc3_ + (5 * Math.random() - 2.5)) * (_root.SCALE / 50);
      s._x = s.x;
      s._y = s.y;
      s.onEnterFrame = function()
      {
         if(_root.frozen)
         {
            return undefined;
         }
         this._xscale += 2;
         this._yscale += 2;
         this._alpha -= 4 - Math.random() * 4;
         this.xspeed *= 0.95;
         this.yspeed *= 0.95;
         this.x += this.xspeed;
         this.y += this.yspeed;
         this._x = this.x;
         this._y = this.y;
         if(this._alpha <= 0)
         {
            this.removeMovieClip();
         }
      };
      i++;
   }
   if(deadly == 0)
   {
      var i = 0;
      while(i < _root.TANKS)
      {
         if(_root.game["tank" + i].alive && hitCheck(_root.game["tank" + i],{x:0,y:0}))
         {
            _root.registerHit(owner,_root.game["tank" + i]);
            owner.remoteControlling = false;
            _root.setWeapon(owner,"bullet");
            _root.destroyTank(i);
            this.destroy();
         }
         i++;
      }
   }
   if(deadly > 0)
   {
      deadly--;
   }
   lifetime--;
   var _loc5_;
   if(lifetime <= 0)
   {
      owner.remoteControlling = false;
      _root.setWeapon(owner,"bullet");
      if(_root.soundOn)
      {
         _root.soundPoof.start();
      }
      _loc5_ = 0;
      while(_loc5_ < _root.NUMBEROFSMOKECLOUDS * 2)
      {
         s = _root.game.createEmptyMovieClip("smokeremotebullet" + _root.game.getNextHighestDepth(),_root.game.getNextHighestDepth());
         s.lineStyle(5 * (_root.SCALE / 50),Math.round(random(4)) * 1118481,10 + random(20));
         s.moveTo(0,0);
         s.lineTo(0,1);
         s.xspeed = xSpeed * _root.REMOTEHITCHECKINTERVALS + 0.5 * (Math.random() * 8 - 4) * (_root.SCALE / 50);
         s.yspeed = ySpeed * _root.REMOTEHITCHECKINTERVALS + 0.5 * (Math.random() * 8 - 4) * (_root.SCALE / 50);
         s.x = _X;
         s.y = _Y;
         s._x = s.x;
         s._y = s.y;
         s.hitCheck = function(mc, point)
         {
            this.localToGlobal(point);
            if(mc.hitTest(point.x,point.y,true))
            {
               return true;
            }
            return false;
         };
         s.onEnterFrame = function()
         {
            if(_root.frozen)
            {
               return undefined;
            }
            this._xscale += 2;
            this._yscale += 2;
            this._alpha -= 15 - Math.random() * 2;
            this.xspeed *= 0.93;
            this.yspeed *= 0.93;
            this.x += this.xspeed;
            this.y += this.yspeed;
            this._x = this.x;
            this._y = this.y;
            if(this.hitCheck(_root.game.mazemc,{x:0,y:0}))
            {
               this.xspeed *= 0.25;
               this.yspeed *= 0.25;
            }
            if(this._alpha <= 0)
            {
               this.removeMovieClip();
            }
         };
         _loc5_ = _loc5_ + 1;
      }
      this.destroy();
   }
};
