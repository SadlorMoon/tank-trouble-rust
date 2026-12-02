function trail(angle)
{
   var _loc6_ = _root.game.getNextHighestDepth();
   s = _root.game.createEmptyMovieClip("elToroTrail-" + _loc6_,_root.game.getNextHighestDepth());
   owner.swapDepths(s);
   s.beginFill(myColor,100);
   var _loc3_ = {x:elToroPositionA.x - Math.cos(angle) * _root.SCALE * 5.5 / 16,y:elToroPositionA.y - Math.sin(angle) * _root.SCALE * 5.5 / 16};
   var _loc4_ = {x:elToroPositionB.x - Math.cos(angle) * _root.SCALE * 5.5 / 16,y:elToroPositionB.y - Math.sin(angle) * _root.SCALE * 5.5 / 16};
   s.moveTo(oldTrailPosA.x,oldTrailPosA.y);
   s.lineTo(_loc3_.x,_loc3_.y);
   s.lineTo(_loc4_.x,_loc4_.y);
   s.lineTo(oldTrailPosB.x,oldTrailPosB.y);
   s.lineTo(oldTrailPosA.x,oldTrailPosA.y);
   s.endFill();
   oldTrailPosA = _loc3_;
   oldTrailPosB = _loc4_;
   s._alpha = 80;
   s.onEnterFrame = function()
   {
      if(_root.frozen)
      {
         return undefined;
      }
      this._alpha -= 20;
      if(this._alpha <= 0)
      {
         this.removeMovieClip();
      }
   };
}
function snort(angle)
{
   var _loc4_ = 0;
   var _loc6_;
   var _loc7_;
   var _loc5_;
   while(_loc4_ < _root.ELTORONUMBEROFSNORTS)
   {
      _loc6_ = Math.random() > 0.5;
      _loc7_ = _root.game.getNextHighestDepth();
      s = _root.game.createEmptyMovieClip("elToroSnort-" + _loc7_,_root.game.getNextHighestDepth());
      owner.swapDepths(s);
      s.lineStyle(4 * (_root.SCALE / 50),Math.round(random(4) + 6) * 1118481,20);
      s.moveTo(0,0);
      s.lineTo(0,1);
      if(_loc6_)
      {
         s.xspeed = (Math.sin(angle + 0.9) * 5 + 2 * (Math.random() - 0.5)) * (_root.SCALE / 50);
         s.yspeed = ((- Math.cos(angle + 0.9)) * 5 + 2 * (Math.random() - 0.5)) * (_root.SCALE / 50);
      }
      else
      {
         s.xspeed = ((- Math.sin(angle - 0.9)) * 5 + 2 * (Math.random() - 0.5)) * (_root.SCALE / 50);
         s.yspeed = (Math.cos(angle - 0.9) * 5 + 2 * (Math.random() - 0.5)) * (_root.SCALE / 50);
      }
      _loc5_ = Math.sqrt(xSpeed * xSpeed + ySpeed * ySpeed);
      if(isNaN(_loc5_))
      {
         _loc5_ = 1;
      }
      if(_loc6_)
      {
         s.x = elToroPosition.x + (- Math.cos(angle) + Math.sin(angle)) * _root.SCALE * 1 / 16;
         s.y = elToroPosition.y + (- Math.sin(angle) - Math.cos(angle)) * _root.SCALE * 1 / 16;
      }
      else
      {
         s.x = elToroPosition.x + (- Math.cos(angle) - Math.sin(angle)) * _root.SCALE * 1 / 16;
         s.y = elToroPosition.y + (- Math.sin(angle) + Math.cos(angle)) * _root.SCALE * 1 / 16;
      }
      s._x = s.x;
      s._y = s.y;
      s.onEnterFrame = function()
      {
         if(_root.frozen)
         {
            return undefined;
         }
         this._xscale += 5;
         this._yscale += 5;
         this._alpha -= 10 - Math.random() * 10;
         this.xspeed *= 0.85;
         this.yspeed *= 0.85;
         this.x += this.xspeed;
         this.y += this.yspeed;
         this._x = this.x;
         this._y = this.y;
         if(this._alpha <= 0)
         {
            this.removeMovieClip();
         }
      };
      _loc4_ = _loc4_ + 1;
   }
}
function impact(x, y, speedX, speedY)
{
   if(_root.soundOn)
   {
      _root["soundBounce" + random(2)].start();
   }
   hitCount++;
   var _loc5_ = 0;
   var _loc4_;
   var _loc3_;
   while(_loc5_ < 10)
   {
      p = _root.game.createEmptyMovieClip("particle-" + _root.game.getNextHighestDepth(),_root.game.getNextHighestDepth());
      _loc4_ = Math.random() * 360;
      _loc3_ = (0.5 + Math.random()) * (_root.SCALE / 50);
      p.lineStyle(Math.random() * 2 * (_root.SCALE / 50),myColor);
      p.moveTo(0,0);
      p.lineTo(1,0);
      p.xspeed = Math.cos(_loc4_) * _loc3_ + 2 * speedX;
      p.yspeed = Math.sin(_loc4_) * _loc3_ + 2 * speedY;
      p.x = x + p.xspeed;
      p.y = y + p.yspeed;
      p._x = p.x;
      p._y = p.y;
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
            this.alpha -= 5;
         }
         if(this.alpha <= 0)
         {
            this.removeMovieClip();
         }
      };
      _loc5_ = _loc5_ + 1;
   }
}
function repulseBullet(bullet)
{
   var _loc7_ = _root.squaredDistanceToLine(elToroPositionA,elToroPositionB,bullet);
   var _loc4_;
   var _loc6_;
   var _loc3_;
   var _loc8_;
   var _loc5_;
   if(_loc7_ < _root.ELTOROSIZE * _root.ELTOROSIZE)
   {
      _loc4_ = {x:elToroPosition.x - bullet.x,y:elToroPosition.y - bullet.y};
      _loc6_ = _loc4_.x * bullet.xSpeed + _loc4_.y * bullet.ySpeed;
      if(_loc6_ > 0)
      {
         bullet.xSpeed = - bullet.xSpeed;
         bullet.ySpeed = - bullet.ySpeed;
         _loc3_ = {x:Math.sin((owner._rotation - 90) * 3.141592653589793 / 180),y:- Math.cos((owner._rotation - 90) * 3.141592653589793 / 180)};
         _loc8_ = _loc3_.x * _loc3_.x + _loc3_.y * _loc3_.y;
         _loc5_ = (bullet.xSpeed * _loc3_.x + bullet.ySpeed * _loc3_.y) / _loc8_;
         bullet.xSpeed -= 2 * _loc3_.x * _loc5_;
         bullet.ySpeed -= 2 * _loc3_.y * _loc5_;
         impact(elToroPosition.x,elToroPosition.y,bullet.xSpeed,bullet.ySpeed);
      }
   }
}
var elToroPosition;
var elToroPositionA;
var elToroPositionB;
var hitCount = 0;
var oldForwardSpeed = owner.forwardSpeed;
var oldTrailPosA;
var oldTrailPosB;
onEnterFrame = function()
{
   if(_root.frozen)
   {
      return undefined;
   }
   if(!owner.alive)
   {
      owner.equipment = undefined;
      owner.currentEquipment = "";
      this.removeMovieClip();
   }
   if(hitCount >= 5)
   {
      owner.equipment = undefined;
      owner.currentEquipment = "";
      owner.elToroReady = true;
      owner.forwardSpeed = oldForwardSpeed;
      _root.setWeapon(owner,"bullet");
      this.removeMovieClip();
   }
   var _loc3_ = (owner._rotation - 90) * 3.141592653589793 / 180;
   elToroPosition = {x:owner._x + Math.cos(_loc3_) * _root.SCALE * 4.5 / 16,y:owner._y + Math.sin(_loc3_) * _root.SCALE * 4.5 / 16};
   elToroPositionA = {x:elToroPosition.x + Math.sin(_loc3_) * _root.SCALE * 3 / 16,y:elToroPosition.y - Math.cos(_loc3_) * _root.SCALE * 3 / 16};
   elToroPositionB = {x:elToroPosition.x - Math.sin(_loc3_) * _root.SCALE * 3 / 16,y:elToroPosition.y + Math.cos(_loc3_) * _root.SCALE * 3 / 16};
   if(charging)
   {
      if(chargeCounter > 0)
      {
         chargeCounter--;
      }
      if(chargeCounter > _root.ELTOROCHARGETIME - _root.ELTOROSNORTTIME)
      {
         snort(_loc3_);
      }
      if(chargeCounter == 0)
      {
         charging = false;
         running = true;
         owner.forwardSpeed = 8 * (_root.SCALE / 50);
         oldTrailPosA = {x:elToroPositionA.x - Math.cos(_loc3_) * _root.SCALE * 5.5 / 16,y:elToroPositionA.y - Math.sin(_loc3_) * _root.SCALE * 5.5 / 16};
         oldTrailPosB = {x:elToroPositionB.x - Math.cos(_loc3_) * _root.SCALE * 5.5 / 16,y:elToroPositionB.y - Math.sin(_loc3_) * _root.SCALE * 5.5 / 16};
      }
   }
   if(running)
   {
      if(!owner.attemptToMove(true,false,false,false))
      {
         if(_root.soundOn)
         {
            _root.soundExplosion3.start();
         }
         runCounter = 1;
         _root.shake = Math.max(_root.MAXSHAKE,_root.shake + 7);
      }
      trail(_loc3_);
      if(runCounter > 0)
      {
         runCounter--;
      }
      if(runCounter == 0)
      {
         owner.equipment = undefined;
         owner.currentEquipment = "";
         owner.elToroReady = true;
         owner.forwardSpeed = oldForwardSpeed;
         _root.setWeapon(owner,"bullet");
         this.removeMovieClip();
      }
   }
};
