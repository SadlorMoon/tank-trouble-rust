function hitCheck(mc, point)
{
   localToGlobal(point);
   if(mc.hitTest(point.x,point.y,true))
   {
      return true;
   }
   return false;
}
function hitCheck2(mc, point)
{
   mc.localToGlobal(point);
   if(this.hitTest(point.x,point.y,true))
   {
      return true;
   }
   return false;
}
var collisionPoints = new Array();
var rayThickness = 0;
var ballSize = 0;
var particleCounter = 0;
var ownerColor = 16711680 * owner.turretColor.r / 255 + 65280 * owner.turretColor.g / 255 + 255 * owner.turretColor.b / 255;
var darkerOwnerColor = ownerColor;
var colors = new Array(16777215,ownerColor,16777215,ownerColor,16777215,ownerColor,16777215,ownerColor,16777215,ownerColor);
var alphas = new Array(100,100,100,100,100,100,100,100,100,100);
var fractions = new Array(0,25,50,75,100,125,150,175,200,225);
var nextColor = 16777215;
var lengthCounter = 0;
var biggestCircleCenter;
var biggestCircleRadius;
var biggestCircleStartAngle;
var straightLine;
var leftSide;
onEnterFrame = function()
{
   if(_root.frozen)
   {
      _root.soundDeathRayCharge.stop("soundDeathRayCharge");
      _root.soundDeathRayFire.stop("soundDeathRayFire");
      return undefined;
   }
   if(!owner.alive)
   {
      _root.soundDeathRayCharge.stop("soundDeathRayCharge");
      _root.soundDeathRayFire.stop("soundDeathRayFire");
      this.removeMovieClip();
   }
   if(warmup > 0)
   {
      ballSize += 0.75;
      warmup--;
   }
   var _loc21_;
   var _loc18_;
   var _loc7_;
   var _loc15_;
   var _loc3_;
   var _loc9_;
   var _loc17_;
   var _loc12_;
   var _loc8_;
   var _loc16_;
   var _loc14_;
   var _loc4_;
   var _loc11_;
   if(warmup == 0)
   {
      _root.soundDeathRayCharge.stop("soundDeathRayCharge");
      if(_root.soundOn)
      {
         _root.soundDeathRayFire.start();
      }
      x = 0;
      y = 0;
      _loc21_ = new Object({x:0,y:0});
      _loc18_ = new Object({x:xSpeed * 400,y:ySpeed * 400});
      _loc7_ = new Object({x:_loc18_.y,y:- _loc18_.x});
      biggestCircleRadius = 0;
      straightLine = true;
      _loc15_ = 0;
      while(_loc15_ < _root.TANKS)
      {
         _loc3_ = _root.game["tank" + _loc15_];
         if(_loc3_ != owner)
         {
            if(_loc3_.alive)
            {
               _loc9_ = new Object({x:_loc3_.x - this._x,y:_loc3_.y - this._y});
               if(_loc18_.x * _loc9_.x + _loc18_.y * _loc9_.y > 0)
               {
                  straightLine = Math.abs(_loc7_.x * _loc9_.x + _loc7_.y * _loc9_.y) <= 0.00001;
                  if(straightLine)
                  {
                     break;
                  }
                  _loc17_ = Math.sqrt(_loc7_.x * _loc7_.x + _loc7_.y * _loc7_.y);
                  _loc7_.x /= _loc17_;
                  _loc7_.y /= _loc17_;
                  _loc12_ = (_loc9_.x * _loc9_.x + _loc9_.y * _loc9_.y) / (2 * _loc7_.x * _loc9_.x + 2 * _loc7_.y * _loc9_.y);
                  if(_loc12_ > 0)
                  {
                     _loc12_ = Math.max(650 * (_root.SCALE / 50),_loc12_);
                  }
                  else
                  {
                     _loc12_ = Math.min(-650 * (_root.SCALE / 50),_loc12_);
                  }
                  _loc8_ = new Object({x:_loc7_.x * _loc12_,y:_loc7_.y * _loc12_});
                  _loc16_ = Math.sqrt(_loc8_.x * _loc8_.x + _loc8_.y * _loc8_.y);
                  if(_loc16_ > biggestCircleRadius || _loc16_ == biggestCircleRadius && Math.random() >= 0.5)
                  {
                     biggestCircleRadius = _loc16_;
                     biggestCircleCenter = _loc8_;
                     if(- _loc8_.x != 0)
                     {
                        if(- _loc8_.x > 0)
                        {
                           biggestCircleStartAngle = 1.570796 + Math.atan((- _loc8_.y) / (- _loc8_.x));
                        }
                        else
                        {
                           biggestCircleStartAngle = -1.570796 + Math.atan((- _loc8_.y) / (- _loc8_.x));
                        }
                     }
                     else if(- _loc8_.y > 0)
                     {
                        biggestCircleStartAngle = 3.141593;
                     }
                     else if(- _loc8_.y < 0)
                     {
                        biggestCircleStartAngle = 0;
                     }
                     biggestCircleStartAngle -= 1.570796;
                     leftSide = _loc7_.x * _loc9_.x + _loc7_.y * _loc9_.y > 0;
                  }
               }
            }
         }
         _loc15_ = _loc15_ + 1;
      }
      _loc14_ = false;
      while(hitCheck(_root.game.mazebg,{x:x,y:y}))
      {
         if(straightLine)
         {
            x += xSpeed;
            y += ySpeed;
         }
         else
         {
            _loc4_ = (!leftSide ? 1 : -1) * Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
            x = biggestCircleCenter.x + Math.cos(biggestCircleStartAngle + lengthCounter * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
            y = biggestCircleCenter.y + Math.sin(biggestCircleStartAngle + lengthCounter * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         }
         lengthCounter++;
         if(hitCheck(_root.game.mazemc,{x:x,y:y}))
         {
            if(!_loc14_)
            {
               _loc11_ = {x:x,y:y};
               localToGlobal(_loc11_);
               _root.game.mazebg.globalToLocal(_loc11_);
               collisionPoints.push(_loc11_);
               _loc14_ = true;
            }
         }
         else if(_loc14_)
         {
            _loc11_ = {x:x,y:y};
            localToGlobal(_loc11_);
            _root.game.mazebg.globalToLocal(_loc11_);
            collisionPoints.push(_loc11_);
         }
         _loc14_ = false;
      }
      if(straightLine)
      {
         while(!hitCheck(_root.game.mazebg,{x:x + 2.5 * (_root.SCALE / 50),y:y}) || !hitCheck(_root.game.mazebg,{x:x - 2.5 * (_root.SCALE / 50),y:y}) || !hitCheck(_root.game.mazebg,{x:x,y:y + 2.5 * (_root.SCALE / 50)}) || !hitCheck(_root.game.mazebg,{x:x,y:y - 2.5 * (_root.SCALE / 50)}))
         {
            x -= xSpeed;
            y -= ySpeed;
            lengthCounter--;
         }
      }
      else
      {
         while(!hitCheck(_root.game.mazebg,{x:x + 2.5 * (_root.SCALE / 50),y:y}) || !hitCheck(_root.game.mazebg,{x:x - 2.5 * (_root.SCALE / 50),y:y}) || !hitCheck(_root.game.mazebg,{x:x,y:y + 2.5 * (_root.SCALE / 50)}) || !hitCheck(_root.game.mazebg,{x:x,y:y - 2.5 * (_root.SCALE / 50)}))
         {
            lengthCounter--;
            x = biggestCircleCenter.x + Math.cos(biggestCircleStartAngle + lengthCounter * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
            y = biggestCircleCenter.y + Math.sin(biggestCircleStartAngle + lengthCounter * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         }
      }
      active = true;
      warmup--;
   }
   var _loc10_;
   var _loc13_;
   var _loc5_;
   var _loc6_;
   if(active)
   {
      ballSize = Math.max(0,ballSize - 5);
      rayThickness = Math.min(5,rayThickness + 1);
      _loc15_ = 0;
      while(_loc15_ < collisionPoints.length)
      {
         _loc10_ = 0;
         while(_loc10_ < 1)
         {
            if(Math.random() <= 0.5)
            {
               p = _root.game.mazebg.createEmptyMovieClip("particle" + particleCounter + "-" + _root.game.mazebg.getNextHighestDepth(),_root.game.mazebg.getNextHighestDepth());
               this.swapDepths(p);
               particleCounter++;
               _loc13_ = Math.random() * 360;
               _loc4_ = (0.5 + 2 * Math.random()) * (_root.SCALE / 50);
               p.x = collisionPoints[_loc15_].x;
               p.y = collisionPoints[_loc15_].y;
               p._x = p.x;
               p._y = p.y;
               p.lineStyle((Math.random() + 1) * (_root.SCALE / 50),Math.random() <= 0.7 ? ownerColor : darkerOwnerColor);
               p.moveTo(0,0);
               _loc5_ = 0;
               _loc6_ = 0;
               _loc10_ = 0;
               while(_loc10_ < 8)
               {
                  _loc5_ += Math.random() * 10 - 5;
                  _loc6_ += Math.random() * 10 - 5;
                  p.lineTo(_loc5_ * (_root.SCALE / 50),_loc6_ * (_root.SCALE / 50));
                  _loc10_ = _loc10_ + 1;
               }
               p.onEnterFrame = function()
               {
                  if(_root.frozen)
                  {
                     return undefined;
                  }
                  this.removeMovieClip();
               };
            }
            _loc10_ = _loc10_ + 1;
         }
         _loc15_ = _loc15_ + 1;
      }
      _loc15_ = 0;
      while(_loc15_ < collisionPoints.length)
      {
         if(Math.random() <= 0.5)
         {
            p = _root.game.mazebg.createEmptyMovieClip("particle" + particleCounter + "-" + _root.game.mazebg.getNextHighestDepth(),_root.game.mazebg.getNextHighestDepth());
            this.swapDepths(p);
            particleCounter++;
            _loc13_ = Math.random() * 360;
            _loc4_ = (0.5 + 2 * Math.random()) * (_root.SCALE / 50);
            p.x = collisionPoints[_loc15_].x;
            p.y = collisionPoints[_loc15_].y;
            p._x = p.x;
            p._y = p.y;
            p.lineStyle((Math.random() * 2 + 1) * (_root.SCALE / 50),5066061);
            p.moveTo(0,0);
            p.lineTo(1,0);
            p.xspeed = Math.cos(_loc13_) * _loc4_;
            p.yspeed = Math.sin(_loc13_) * _loc4_;
            p.lifetime = 12;
            p.alpha = 100;
            p.onEnterFrame = function()
            {
               if(_root.frozen)
               {
                  return undefined;
               }
               this.x += this.xspeed;
               this.y += this.yspeed;
               this._x = this.x;
               this._y = this.y;
               this._alpha = this.alpha;
               this.xspeed *= 0.95;
               this.yspeed *= 0.95;
               this.lifetime = this.lifetime - 1;
               if(this.lifetime <= 0)
               {
                  this.alpha -= 25;
               }
               if(this.alpha <= 0)
               {
                  this.removeMovieClip();
               }
            };
         }
         _loc15_ = _loc15_ + 1;
      }
      _loc15_ = 0;
      while(_loc15_ < _root.TANKS)
      {
         _loc3_ = _root.game["tank" + _loc15_];
         if(_loc3_ != owner)
         {
            if(_loc3_.alive)
            {
               _loc10_ = 0;
               while(_loc10_ < _loc3_.hitPointsFront.length)
               {
                  if(_loc3_.alive && hitCheck2(_loc3_,{x:_loc3_.hitPointsFront[_loc10_].x,y:_loc3_.hitPointsFront[_loc10_].y}))
                  {
                     _root.registerHit(owner,_loc3_);
                     _root.destroyTank(_loc15_);
                     break;
                  }
                  _loc10_ = _loc10_ + 1;
               }
               _loc10_ = 0;
               while(_loc10_ < _loc3_.hitPointsLeft.length)
               {
                  if(_loc3_.alive && hitCheck2(_loc3_,{x:_loc3_.hitPointsLeft[_loc10_].x,y:_loc3_.hitPointsLeft[_loc10_].y}))
                  {
                     _root.registerHit(owner,_loc3_);
                     _root.destroyTank(_loc15_);
                     break;
                  }
                  _loc10_ = _loc10_ + 1;
               }
               _loc10_ = 0;
               while(_loc10_ < _loc3_.hitPointsRear.length)
               {
                  if(_loc3_.alive && hitCheck2(_loc3_,{x:_loc3_.hitPointsRear[_loc10_].x,y:_loc3_.hitPointsRear[_loc10_].y}))
                  {
                     _root.registerHit(owner,_loc3_);
                     _root.destroyTank(_loc15_);
                     break;
                  }
                  _loc10_ = _loc10_ + 1;
               }
            }
         }
         _loc15_ = _loc15_ + 1;
      }
   }
   if(!active && warmup < 0)
   {
      rayThickness -= 3;
      if(rayThickness <= 0)
      {
         owner.deathRayReady = true;
         owner.turret.gotoAndStop(20);
         this.removeMovieClip();
      }
   }
   if(fractions[0] <= 0)
   {
      fractions.shift();
      fractions.push(250);
      colors.shift();
      colors.push(nextColor);
      if(nextColor == ownerColor)
      {
         nextColor = 16777215;
      }
      else
      {
         nextColor = ownerColor;
      }
   }
   _loc15_ = 0;
   while(_loc15_ < fractions.length)
   {
      fractions[_loc15_] -= 5;
      _loc15_ = _loc15_ + 1;
   }
   clear();
   lineStyle(rayThickness * (_root.SCALE / 50));
   lineGradientStyle("linear",colors,alphas,fractions,{matrixType:"box",x:-750 * (_root.SCALE / 50),y:-750 * (_root.SCALE / 50),w:1500 * (_root.SCALE / 50),h:1500 * (_root.SCALE / 50),r:(owner._rotation + 90) / 180 * 3.141593});
   moveTo(0,0);
   if(straightLine)
   {
      lineTo(x,y);
   }
   else
   {
      _loc15_ = 0;
      while(_loc15_ <= lengthCounter)
      {
         _loc4_ = (!leftSide ? 1 : -1) * Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
         _loc5_ = biggestCircleCenter.x + Math.cos(biggestCircleStartAngle + _loc15_ * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         _loc6_ = biggestCircleCenter.y + Math.sin(biggestCircleStartAngle + _loc15_ * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         lineTo(_loc5_,_loc6_);
         _loc15_ = _loc15_ + 1;
      }
   }
   lineStyle(0.5 * rayThickness * (_root.SCALE / 50));
   lineGradientStyle("linear",colors,alphas,fractions,{matrixType:"box",x:-750 * (_root.SCALE / 50),y:-750 * (_root.SCALE / 50),w:1500 * (_root.SCALE / 50),h:1500 * (_root.SCALE / 50),r:(owner._rotation - 90) / 180 * 3.141593});
   moveTo(0,0);
   if(straightLine)
   {
      lineTo(x,y);
   }
   else
   {
      _loc15_ = 0;
      while(_loc15_ <= lengthCounter)
      {
         _loc4_ = (!leftSide ? 1 : -1) * Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
         _loc5_ = biggestCircleCenter.x + Math.cos(biggestCircleStartAngle + _loc15_ * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         _loc6_ = biggestCircleCenter.y + Math.sin(biggestCircleStartAngle + _loc15_ * _loc4_ / biggestCircleRadius) * biggestCircleRadius;
         lineTo(_loc5_,_loc6_);
         _loc15_ = _loc15_ + 1;
      }
   }
   if(active)
   {
      lifetime--;
   }
   if(lifetime == 0)
   {
      active = false;
   }
};
