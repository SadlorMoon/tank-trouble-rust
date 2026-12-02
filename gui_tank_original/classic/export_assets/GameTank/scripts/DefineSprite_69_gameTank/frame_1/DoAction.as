function drawHitPoints(points, scale)
{
   i = 0;
   while(i < points.length)
   {
      this.lineStyle(10,65280);
      this.moveTo(points[i].x * scale,points[i].y * scale);
      this.lineTo(points[i].x * scale + 1,points[i].y * scale);
      i++;
   }
}
function hitCheck(points)
{
   i = 0;
   var _loc2_;
   while(i < points.length)
   {
      _loc2_ = {x:points[i].x,y:points[i].y};
      localToGlobal(_loc2_);
      if(_root.game.mazemc.hitTest(_loc2_.x,_loc2_.y,true))
      {
         return true;
      }
      i++;
   }
   return false;
}
function expandedHitCheck(points, scale)
{
   i = 0;
   var _loc2_;
   while(i < points.length)
   {
      _loc2_ = {x:points[i].x * scale,y:points[i].y * scale};
      localToGlobal(_loc2_);
      if(_root.game.mazemc.hitTest(_loc2_.x,_loc2_.y,true))
      {
         return true;
      }
      i++;
   }
   return false;
}
function destroy()
{
   alive = false;
   _visible = false;
   if(!mouseTank)
   {
      Key.removeListener(keyListener);
   }
}
function attemptToMove(forward, backup, turnLeft, turnRight)
{
   STEPS = 5;
   movesSuc = 0;
   turnsSuc = 0;
   moveSize = 0;
   turnSize = 0;
   if(forward)
   {
      moveSize = forwardSpeed / STEPS;
   }
   if(backup)
   {
      moveSize -= backUpSpeed / STEPS;
   }
   if(turnLeft)
   {
      turnSize = (- turnSpeed) / STEPS;
   }
   if(turnRight)
   {
      turnSize += turnSpeed / STEPS;
   }
   hitSomething = false;
   var _loc2_ = 0;
   while(_loc2_ < STEPS)
   {
      _rotation = _rotation + turnSize;
      x += Math.cos((_rotation - 90) * 3.141592653589793 / 180) * moveSize;
      y += Math.sin((_rotation - 90) * 3.141592653589793 / 180) * moveSize;
      _loc2_ = _loc2_ + 1;
   }
   _X = x;
   _Y = y;
   if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
   {
      x = oldX;
      y = oldY;
      _X = oldX;
      _Y = oldY;
      if(!mouseTank || _root.settingsUseNewMouseControl)
      {
         _rotation = oldRot;
      }
      _loc2_ = 0;
      while(_loc2_ < STEPS)
      {
         if(!mouseTank || _root.settingsUseNewMouseControl)
         {
            oldRot = _rotation;
            _rotation = _rotation + turnSize;
            if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
            {
               _rotation = oldRot;
               hitSomething = true;
            }
         }
         else if(mouseTank && !_root.settingsUseNewMouseControl)
         {
            if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
            {
               if(!_root.settingsUseSmoothCollision)
               {
                  _rotation = oldRot;
               }
               hitSomething = true;
            }
         }
         oldX = x;
         oldY = y;
         x += Math.cos((_rotation - 90) * 3.141592653589793 / 180) * moveSize;
         y += Math.sin((_rotation - 90) * 3.141592653589793 / 180) * moveSize;
         _X = x;
         _Y = y;
         if(moveSize > 0 && hitCheck(hitPointsFront))
         {
            x = oldX;
            y = oldY;
            _X = oldX;
            _Y = oldY;
            hitSomething = true;
         }
         else if(moveSize < 0 && hitCheck(hitPointsRear))
         {
            x = oldX;
            y = oldY;
            _X = oldX;
            _Y = oldY;
            hitSomething = true;
         }
         _loc2_ = _loc2_ + 1;
      }
      if(_root.settingsUseSmoothCollision && hitSomething)
      {
         _loc2_ = 0;
         while(_loc2_ < 2)
         {
            if(mouseTank && !_root.settingsUseNewMouseControl)
            {
               attemptToClearFrontAndBack();
            }
            else if(_rotation == oldRot)
            {
               attemptToClearLeftAndRight(moveSize);
               attemptToClearFrontAndBack();
               if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
               {
                  _rotation = oldRot;
                  if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
                  {
                     x = oldX;
                     y = oldY;
                     _X = oldX;
                     _Y = oldY;
                  }
               }
            }
            preventGettingStuckOnCorner();
            _loc2_ = _loc2_ + 1;
         }
         spawnSmokeSkidMarks(moveSize);
         if(Math.random() > 0.3)
         {
            spawnRubbleSkidMarks(moveSize);
         }
      }
   }
   offset = (360 + _rotation) % turnSpeed;
   if(!hitSomething && offset != 0 && (!mouseTank || _root.settingsUseNewMouseControl))
   {
      if(offset < turnSpeed / 2)
      {
         _rotation = _rotation - offset;
         if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
         {
            _rotation = _rotation + offset;
         }
      }
      else
      {
         _rotation = _rotation + (turnSpeed - offset);
         if(hitCheck(hitPointsFront) || hitCheck(hitPointsRear) || hitCheck(hitPointsLeft) || hitCheck(hitPointsRight))
         {
            _rotation = _rotation - (turnSpeed - offset);
         }
      }
   }
   return !hitSomething;
}
function preventGettingStuckOnCorner()
{
   if(hitCheck(hitPointsLeft) && !expandedHitCheck(hitPointsRight,1.1))
   {
      x += Math.cos(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
      y += Math.sin(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
      _X = x;
      _Y = y;
   }
   else if(hitCheck(hitPointsRight) && !expandedHitCheck(hitPointsLeft,1.1))
   {
      x += Math.cos((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
      y += Math.sin((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
      _X = x;
      _Y = y;
   }
}
function attemptToClearLeftAndRight(moveSize)
{
   if(expandedHitCheck(hitPointsLeft,1.4))
   {
      if(moveSize == 0)
      {
         x += Math.cos(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         y += Math.sin(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         _X = x;
         _Y = y;
      }
      _rotation = _rotation + (moveSize < 0 ? -1 : 1) * turnSpeed / STEPS;
   }
   else if(expandedHitCheck(hitPointsRight,1.4))
   {
      if(moveSize == 0)
      {
         x += Math.cos((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         y += Math.sin((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         _X = x;
         _Y = y;
      }
      _rotation = _rotation - (moveSize < 0 ? -1 : 1) * turnSpeed / STEPS;
   }
   else
   {
      _rotation = _rotation + (Math.random() <= 0.5 ? 0.5 : -0.5) * turnSpeed / STEPS;
   }
}
function attemptToClearFrontAndBack()
{
   var _loc1_ = expandedHitCheck(hitPointsFront,1.1);
   var _loc2_ = expandedHitCheck(hitPointsRear,1.1);
   if(_loc1_ && !_loc2_)
   {
      x += Math.cos((_rotation - 90) * 3.141592653589793 / 180) * (- backUpSpeed) / STEPS;
      y += Math.sin((_rotation - 90) * 3.141592653589793 / 180) * (- backUpSpeed) / STEPS;
      _X = x;
      _Y = y;
   }
   else if(_loc2_ && !_loc1_)
   {
      x += Math.cos((_rotation - 90) * 3.141592653589793 / 180) * forwardSpeed / STEPS;
      y += Math.sin((_rotation - 90) * 3.141592653589793 / 180) * forwardSpeed / STEPS;
      _X = x;
      _Y = y;
   }
   else if(_loc2_ && _loc1_)
   {
      if(expandedHitCheck(hitPointsLeft,1.4))
      {
         x += Math.cos(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         y += Math.sin(_rotation * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         _X = x;
         _Y = y;
      }
      else
      {
         x += Math.cos((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         y += Math.sin((_rotation - 180) * 3.141592653589793 / 180) * backUpSpeed / STEPS;
         _X = x;
         _Y = y;
      }
   }
}
function spawnRubbleSkidMarks(moveSize)
{
   var _loc3_ = 0;
   var _loc5_;
   while(_loc3_ < 1)
   {
      s = _root.game.mazebg.createEmptyMovieClip("skidmarksmoke" + this + "-" + _loc3_ + "-" + _root.game.mazebg.getNextHighestDepth(),_root.game.mazebg.getNextHighestDepth());
      this.swapDepths(s);
      s.lineStyle(Math.random() * 2 + 1,5066061,100);
      s.moveTo(0,0);
      s.lineTo(0,1);
      _loc5_ = moveSize == 0 ? (Math.random() <= 0.5 ? 0.5 : -0.5) * (_root.SCALE / 50) : - moveSize;
      s.xspeed = _loc5_ * Math.cos((_rotation - 90) * 3.141592653589793 / 180) * 5 + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.yspeed = _loc5_ * Math.sin((_rotation - 90) * 3.141592653589793 / 180) * 5 + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.x = _X + s.xspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50) - s.yspeed * (Math.random() - 0.5) * 4;
      s.y = _Y + s.yspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50) + s.xspeed * (Math.random() - 0.5) * 4;
      s._x = s.x;
      s._y = s.y;
      s.onEnterFrame = function()
      {
         if(_root.frozen)
         {
            return undefined;
         }
         if(this.xspeed < 0.5 && this.yspeed < 0.5)
         {
            this._alpha -= 15 - Math.random() * 10;
         }
         this.xspeed *= 0.85;
         this.yspeed *= 0.85;
         this.x += this.xspeed;
         this.y += this.yspeed;
         this._x = this.x;
         this._y = this.y;
         var _loc3_ = {x:this.x,y:this.y};
         _root.game.mazebg.localToGlobal(_loc3_);
         if(_root.game.mazemc.hitTest(_loc3_.x,_loc3_.y,true))
         {
            this.xspeed = 0;
            this.yspeed = 0;
         }
         if(this._alpha <= 0)
         {
            this.removeMovieClip();
         }
      };
      _loc3_ = _loc3_ + 1;
   }
}
function spawnSmokeSkidMarks(moveSize)
{
   var _loc3_ = 0;
   var _loc4_;
   while(_loc3_ < 2)
   {
      s = _root.game.mazebg.createEmptyMovieClip("skidmarksmoke" + this + "-" + _loc3_ + "-" + _root.game.mazebg.getNextHighestDepth(),_root.game.mazebg.getNextHighestDepth());
      this.swapDepths(s);
      s.lineStyle(10 * (_root.SCALE / 50),11184810,40 + random(20));
      s.moveTo(0,0);
      s.lineTo(0,1);
      _loc4_ = moveSize == 0 ? (Math.random() <= 0.5 ? 0.5 : -0.5) * (_root.SCALE / 50) : - moveSize;
      s.xspeed = _loc4_ * Math.cos((_rotation - 90) * 3.141592653589793 / 180) * 3 + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.yspeed = _loc4_ * Math.sin((_rotation - 90) * 3.141592653589793 / 180) * 3 + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.x = _X + s.xspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.y = _Y + s.yspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50);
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
         this._alpha -= 4 - Math.random() * 2;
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
      _loc3_ = _loc3_ + 1;
   }
}
forwardSpeed = 4 * (_root.SCALE / 50);
backUpSpeed = 2.5 * (_root.SCALE / 50);
turnSpeed = 10;
triggerReleased = true;
bulletsFired = 0;
laserReady = true;
fragFired = false;
alive = true;
gatlingReady = true;
homingReady = true;
minesLayed = 0;
deathRayReady = true;
remoteControlling = false;
electricReady = true;
elToroReady = true;
x = _X;
y = _Y;
hitPointsFront = new Array();
hitPointsFront[0] = {x:(- base._width) / 2,y:(- base._height) / 2};
hitPointsFront[1] = {x:(- base._width) / 4,y:(- base._height) / 2};
hitPointsFront[2] = {x:base._width / 4,y:(- base._height) / 2};
hitPointsFront[3] = {x:base._width / 2,y:(- base._height) / 2};
hitPointsFront[4] = {x:(- turret._width) / 6,y:(- turret._height) / 16 * 11};
hitPointsFront[5] = {x:turret._width / 6,y:(- turret._height) / 16 * 11};
hitPointsRear = new Array();
hitPointsRear[0] = {x:(- base._width) / 2,y:base._height / 2};
hitPointsRear[1] = {x:(- base._width) / 4,y:base._height / 2};
hitPointsRear[2] = {x:0,y:base._height / 2};
hitPointsRear[3] = {x:base._width / 4,y:base._height / 2};
hitPointsRear[4] = {x:base._width / 2,y:base._height / 2};
hitPointsRight = new Array();
hitPointsRight[0] = {x:base._width / 2,y:(- base._height) / 6 * 2};
hitPointsRight[1] = {x:base._width / 2,y:(- base._height) / 6};
hitPointsRight[2] = {x:base._width / 2,y:0};
hitPointsRight[3] = {x:base._width / 2,y:base._height / 6};
hitPointsRight[4] = {x:base._width / 2,y:base._height / 6 * 2};
hitPointsLeft = new Array();
hitPointsLeft[0] = {x:(- base._width) / 2,y:(- base._height) / 6 * 2};
hitPointsLeft[1] = {x:(- base._width) / 2,y:(- base._height) / 6};
hitPointsLeft[2] = {x:(- base._width) / 2,y:0};
hitPointsLeft[3] = {x:(- base._width) / 2,y:base._height / 6};
hitPointsLeft[4] = {x:(- base._width) / 2,y:base._height / 6 * 2};
if(mouseTank)
{
   this.onMouseDown = function()
   {
      if(!_root.sound.hitTest(_root._xmouse,_root._ymouse,false) && !_root.settings.hitTest(_root._xmouse,_root._ymouse,false))
      {
         fire = true;
      }
   };
   this.onMouseUp = function()
   {
      fire = false;
   };
}
var keyLeftDown = false;
var keyForwardDown = false;
var keyRightDown = false;
var keyBackupDown = false;
var keyFireDown = false;
var keyListener = new Object();
if(!mouseTank)
{
   keyListener.onKeyDown = function()
   {
      if(Key.getCode() == KEYTURNLEFT)
      {
         keyLeftDown = true;
      }
      if(Key.getCode() == KEYTURNRIGHT)
      {
         keyRightDown = true;
      }
      if(Key.getCode() == KEYFORWARD)
      {
         keyForwardDown = true;
      }
      if(Key.getCode() == KEYBACKUP)
      {
         keyBackupDown = true;
      }
      if(Key.getCode() == KEYFIRE)
      {
         keyFireDown = true;
      }
   };
   keyListener.onKeyUp = function()
   {
      if(Key.getCode() == KEYTURNLEFT)
      {
         keyLeftDown = false;
      }
      if(Key.getCode() == KEYTURNRIGHT)
      {
         keyRightDown = false;
      }
      if(Key.getCode() == KEYFORWARD)
      {
         keyForwardDown = false;
      }
      if(Key.getCode() == KEYBACKUP)
      {
         keyBackupDown = false;
      }
      if(Key.getCode() == KEYFIRE)
      {
         keyFireDown = false;
      }
   };
   Key.addListener(keyListener);
}
onEnterFrame = function()
{
   var _loc8_ = new Color(this.turret.background);
   _loc8_.setRGB(this.turretColor);
   var _loc11_ = new Color(this.base.background);
   _loc11_.setRGB(this.baseColor);
   this.scoreboard.tankIcon.setTurretColor(this.turretColor);
   this.scoreboard.tankIcon.setTracksColor(this.baseColor);
   var _loc6_;
   if(mouseTank)
   {
      _loc6_ = {x:_root.xMouse,y:_root.yMouse};
      _root.game.mazemc.globalToLocal(_loc6_);
      deltaX = _loc6_.x - _X;
      deltaY = _loc6_.y - _Y;
      deltaLength = Math.sqrt(Math.pow(deltaX,2) + Math.pow(deltaY,2));
      _root.scopeCross._x = _root.xMouse;
      _root.scopeCross._y = _root.yMouse;
      if(deltaLength > 60 && alive)
      {
         _root.scopeCircle._x = _root.game._x + _X + deltaX / deltaLength * 60;
         _root.scopeCircle._y = _root.game._y + _Y + deltaY / deltaLength * 60;
      }
      else
      {
         _root.scopeCircle._x = _root.xMouse;
         _root.scopeCircle._y = _root.yMouse;
      }
      if(_root.settingsUseNewMouseControl)
      {
         if(deltaLength > 120 && alive)
         {
            _root.scopeCircle.gotoAndStop(2);
         }
         else
         {
            _root.scopeCircle.gotoAndStop(1);
         }
      }
   }
   if(_root.frozen)
   {
      return undefined;
   }
   var _loc4_;
   var _loc3_;
   var _loc5_;
   var _loc7_;
   if(alive && !_root.lockedControl(this,currentWeapon))
   {
      oldX = x;
      oldY = y;
      oldRot = _rotation;
      if(mouseTank)
      {
         if(_root.settingsUseNewMouseControl)
         {
            _loc4_ = _rotation;
            _loc5_ = false;
            _loc7_ = deltaLength < 120;
            if(deltaX != 0)
            {
               if(deltaX > 0)
               {
                  _loc3_ = 90 + Math.atan(deltaY / deltaX) * 180 / 3.141592653589793;
               }
               else
               {
                  _loc3_ = -90 + Math.atan(deltaY / deltaX) * 180 / 3.141592653589793;
               }
            }
            else if(deltaY > 0)
            {
               _loc3_ = 180;
            }
            else if(deltaY < 0)
            {
               _loc3_ = 0;
            }
            else
            {
               _loc3_ = _loc4_;
            }
            _loc3_ = Math.round(_loc3_ / turnSpeed) * turnSpeed;
            if(_loc7_ && Math.abs(_loc3_ - _loc4_) > 90 && Math.abs(_loc3_ - _loc4_) < 270)
            {
               _loc5_ = true;
               _loc3_ += 180;
               if(_loc3_ > 180)
               {
                  _loc3_ -= 360;
               }
            }
            if(_loc3_ == 180 && _loc4_ < 0 || _loc3_ == -180 && _loc4_ > 0)
            {
               _loc3_ *= -1;
            }
            if(_loc3_ > _loc4_ + (turnSpeed - 1))
            {
               if(Math.abs(_loc3_ - _loc4_) > 180)
               {
                  turnLeft = true;
                  turnRight = false;
               }
               else
               {
                  turnLeft = false;
                  turnRight = true;
               }
            }
            else if(_loc3_ < _loc4_ - (turnSpeed - 1))
            {
               if(Math.abs(_loc3_ - _loc4_) > 180)
               {
                  turnLeft = false;
                  turnRight = true;
               }
               else
               {
                  turnLeft = true;
                  turnRight = false;
               }
            }
            else
            {
               turnLeft = false;
               turnRight = false;
            }
         }
         else
         {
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
         if(_root.settingsUseNewMouseControl)
         {
            if(deltaLength > 60 && (Math.abs(_loc3_ - _loc4_) < 45 || Math.abs(_loc3_ - _loc4_) > 315))
            {
               forward = !_loc5_;
               backup = _loc5_;
            }
            else
            {
               forward = false;
               backup = false;
            }
         }
         else if(deltaLength > 60)
         {
            forward = true;
            backup = false;
         }
         else
         {
            forward = false;
            backup = false;
         }
      }
      else
      {
         turnLeft = keyLeftDown;
         turnRight = keyRightDown;
         forward = keyForwardDown;
         backup = keyBackupDown;
         fire = keyFireDown;
      }
      if(AI != undefined)
      {
         if(AI.makeDecisionsAndUpdateGoal())
         {
            AI.decideActionsToAchieveGoal();
         }
         AI.setInputToDoActions();
      }
      if(_root.MYTANK != undefined && this != _root.MYTANK)
      {
         turnLeft = _root.PLAYERS[username].turnLeft;
         forward = _root.PLAYERS[username].forward;
         turnRight = _root.PLAYERS[username].turnRight;
         backup = _root.PLAYERS[username].backup;
         fire = _root.PLAYERS[username].fire;
      }
      attemptToMove(forward,backup,turnLeft,turnRight);
      if(fire && triggerReleased && _root.weaponReady(this,currentWeapon))
      {
         triggerReleased = false;
         _root.fireWeapon(this,currentWeapon);
      }
      else if(!fire)
      {
         triggerReleased = true;
      }
   }
   if(equipment != undefined)
   {
      if(currentEquipment == "shield")
      {
         if(equipment.getDepth() < getDepth())
         {
            equipment.swapDepths(_root.game.getNextHighestDepth());
         }
         equipment._x = _X;
         equipment._y = _Y;
      }
   }
};
