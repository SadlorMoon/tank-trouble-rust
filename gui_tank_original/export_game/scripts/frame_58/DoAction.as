function sendPingResultToServer(id)
{
   var _loc2_ = new XML();
   var _loc1_ = new XMLNode(1,"message");
   _loc1_.attributes.type = "result";
   _loc1_.attributes.id = id;
   _loc2_.appendChild(_loc1_);
   var _loc4_ = new XMLNode(1,"message");
   _loc4_.appendChild(new XMLNode(3,"OK"));
   _loc1_.appendChild(_loc4_);
   var _loc3_ = new XMLNode(1,"result");
   _loc3_.appendChild(new XMLNode(3,"true"));
   _loc1_.appendChild(_loc3_);
   connection.send(_loc2_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc2_);
   }
}
function doCountdown()
{
   var _loc3_;
   var _loc2_;
   var _loc6_;
   var _loc4_;
   var _loc7_;
   var _loc5_;
   var _loc8_;
   if(_root.countdownValue > 0)
   {
      _loc3_ = new XML();
      _loc2_ = new XMLNode(1,"message");
      _loc2_.attributes.type = "updateslaves";
      _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
      _loc2_.attributes.id = _loc6_;
      _loc3_.appendChild(_loc2_);
      _loc4_ = new XMLNode(1,"data");
      _loc2_.appendChild(_loc4_);
      _loc7_ = new XMLNode(1,"counter");
      _loc7_.appendChild(new XMLNode(3,_root.countdownValue));
      _loc5_ = new XMLNode(3,"countdown:" + Base64.Encode(_loc7_.toString()));
      _loc4_.appendChild(_loc5_);
      connection.send(_loc3_);
      if(VERBOSE)
      {
         trace("Sending XML: " + _loc3_);
      }
      _root.countdownValue = _root.countdownValue - 1;
   }
   else if(_root.countdownValue == 0)
   {
      _loc3_ = new XML();
      _loc2_ = new XMLNode(1,"message");
      _loc2_.attributes.type = "updateslaves";
      _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
      _loc2_.attributes.id = _loc6_;
      _loc3_.appendChild(_loc2_);
      _loc4_ = new XMLNode(1,"data");
      _loc2_.appendChild(_loc4_);
      _loc8_ = new XMLNode(1,"dummy");
      _loc5_ = new XMLNode(3,"roundstarted:" + Base64.Encode(_loc8_.toString()));
      _loc4_.appendChild(_loc5_);
      connection.send(_loc3_);
      if(VERBOSE)
      {
         trace("Sending XML: " + _loc3_);
      }
      clearInterval(_root.countdownId);
   }
}
function sendRoundStartedToServer()
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "roundstarted";
   var _loc4_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc4_;
   _loc3_.appendChild(_loc2_);
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function sendPlayerUpdateToSlaves()
{
   var _loc7_ = new XML();
   var _loc5_ = new XMLNode(1,"message");
   _loc5_.attributes.type = "updateslaves";
   var _loc9_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc5_.attributes.id = _loc9_;
   _loc7_.appendChild(_loc5_);
   var _loc8_ = new XMLNode(1,"data");
   _loc5_.appendChild(_loc8_);
   var _loc3_ = new XMLNode(1,"tanks");
   var _loc4_ = 0;
   var _loc2_;
   for(var _loc6_ in PLAYERS)
   {
      _loc2_ = new XMLNode(1,"tank");
      _loc2_.attributes.x = PLAYERS[_loc6_].tank.x;
      _loc2_.attributes.y = PLAYERS[_loc6_].tank.y;
      _loc2_.attributes.rot = PLAYERS[_loc6_].tank._rotation;
      _loc2_.attributes.turnLeft = PLAYERS[_loc6_].turnLeft;
      _loc2_.attributes.forward = PLAYERS[_loc6_].forward;
      _loc2_.attributes.turnRight = PLAYERS[_loc6_].turnRight;
      _loc2_.attributes.backup = PLAYERS[_loc6_].backup;
      _loc2_.attributes.fire = PLAYERS[_loc6_].fire;
      _loc2_.attributes.id = _loc6_;
      _loc3_.appendChild(_loc2_);
      _loc4_ = _loc4_ + 1;
   }
   var _loc10_ = new XMLNode(3,"playerupdate:" + Base64.Encode(_loc3_.toString()));
   _loc8_.appendChild(_loc10_);
   connection.send(_loc7_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc7_);
   }
}
function sendPlayerUpdateToMaster()
{
   var _loc4_ = new XML();
   var _loc3_ = new XMLNode(1,"message");
   _loc3_.attributes.type = "updatemaster";
   var _loc7_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc3_.attributes.id = _loc7_;
   _loc4_.appendChild(_loc3_);
   var _loc5_ = new XMLNode(1,"data");
   _loc3_.appendChild(_loc5_);
   var _loc2_ = new XMLNode(1,"tank");
   _loc2_.attributes.x = PLAYERS[_root.MYID].tank.x;
   _loc2_.attributes.y = PLAYERS[_root.MYID].tank.y;
   _loc2_.attributes.rot = PLAYERS[_root.MYID].tank._rotation;
   _loc2_.attributes.turnLeft = PLAYERS[_root.MYID].turnLeft;
   _loc2_.attributes.forward = PLAYERS[_root.MYID].forward;
   _loc2_.attributes.turnRight = PLAYERS[_root.MYID].turnRight;
   _loc2_.attributes.backup = PLAYERS[_root.MYID].backup;
   _loc2_.attributes.fire = PLAYERS[_root.MYID].fire;
   _loc2_.attributes.id = _root.MYID;
   var _loc6_ = new XMLNode(3,"playerupdate:" + Base64.Encode(_loc2_.toString()));
   _loc5_.appendChild(_loc6_);
   connection.send(_loc4_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc4_);
   }
}
function updateMasterPlayer(playerXML)
{
   var _loc3_ = new Object();
   var _loc4_ = new Object();
   var _loc2_ = playerXML.firstChild;
   _loc3_ = {x:parseFloat(_loc2_.attributes.x),y:parseFloat(_loc2_.attributes.y),rot:parseFloat(_loc2_.attributes.rot)};
   _loc4_ = {turnLeft:_loc2_.attributes.turnLeft,forward:_loc2_.attributes.forward,turnRight:_loc2_.attributes.turnRight,backup:_loc2_.attributes.backup,fire:_loc2_.attributes.fire};
   var _loc5_ = _loc2_.attributes.id;
   if(_loc5_ != _root.MYID)
   {
      updatePlayer(_loc5_,_loc3_,_loc4_);
   }
}
function updateSlavePlayer(playerXML)
{
   var _loc6_ = new Array();
   var _loc5_ = new Array();
   var _loc4_ = new Array();
   var _loc2_ = playerXML.firstChild;
   var _loc3_ = 0;
   while(_loc3_ < _loc2_.childNodes.length)
   {
      _loc6_[_loc3_] = {x:parseFloat(_loc2_.childNodes[_loc3_].attributes.x),y:parseFloat(_loc2_.childNodes[_loc3_].attributes.y),rot:parseFloat(_loc2_.childNodes[_loc3_].attributes.rot)};
      _loc5_[_loc3_] = {turnLeft:_loc2_.childNodes[_loc3_].attributes.turnLeft,forward:_loc2_.childNodes[_loc3_].attributes.forward,turnRight:_loc2_.childNodes[_loc3_].attributes.turnRight,backup:_loc2_.childNodes[_loc3_].attributes.backup,fire:_loc2_.childNodes[_loc3_].attributes.fire};
      _loc4_[_loc3_] = _loc2_.childNodes[_loc3_].attributes.id;
      _loc3_ = _loc3_ + 1;
   }
   _loc3_ = 0;
   while(_loc3_ < _loc4_.length)
   {
      if(_loc4_[_loc3_] != _root.MYID)
      {
         updatePlayer(_loc4_[_loc3_],_loc6_[_loc3_],_loc5_[_loc3_]);
      }
      _loc3_ = _loc3_ + 1;
   }
}
function sendBulletUpdateToSlaves(bullets)
{
   var _loc7_ = new XML();
   var _loc6_ = new XMLNode(1,"message");
   _loc6_.attributes.type = "updateslaves";
   var _loc9_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc6_.attributes.id = _loc9_;
   _loc7_.appendChild(_loc6_);
   var _loc8_ = new XMLNode(1,"data");
   _loc6_.appendChild(_loc8_);
   var _loc5_ = new XMLNode(1,"bullets");
   var _loc2_ = 0;
   var _loc3_;
   while(_loc2_ < bullets.length)
   {
      _loc3_ = new XMLNode(1,"bullet");
      _loc3_.attributes.x = bullets[_loc2_].x;
      _loc3_.attributes.y = bullets[_loc2_].y;
      _loc3_.attributes.xSpeed = bullets[_loc2_].xSpeed;
      _loc3_.attributes.ySpeed = bullets[_loc2_].ySpeed;
      _loc3_.attributes.id = bullets[_loc2_].id;
      _loc3_.attributes.lifetime = bullets[_loc2_].lifetime;
      _loc5_.appendChild(_loc3_);
      _loc2_ = _loc2_ + 1;
   }
   var _loc10_ = new XMLNode(3,"bulletupdate:" + Base64.Encode(_loc5_.toString()));
   _loc8_.appendChild(_loc10_);
   connection.send(_loc7_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc7_);
   }
}
function updateSlaveBullets(bulletXML)
{
   var _loc4_ = new Array();
   var _loc5_ = bulletXML.firstChild;
   var _loc2_ = 0;
   while(_loc2_ < _loc5_.childNodes.length)
   {
      _loc4_[_loc2_] = {x:parseFloat(_loc5_.childNodes[_loc2_].attributes.x),y:parseFloat(_loc5_.childNodes[_loc2_].attributes.y),xSpeed:parseFloat(_loc5_.childNodes[_loc2_].attributes.xSpeed),ySpeed:parseFloat(_loc5_.childNodes[_loc2_].attributes.ySpeed),id:_loc5_.childNodes[_loc2_].attributes.id,lifetime:parseInt(_loc5_.childNodes[_loc2_].attributes.lifetime)};
      _loc2_ = _loc2_ + 1;
   }
   _loc2_ = 0;
   var _loc6_;
   var _loc3_;
   while(_loc2_ < _loc4_.length)
   {
      _loc6_ = false;
      for(var _loc11_ in _root.game)
      {
         if(_loc11_.indexOf("bullet") == 0)
         {
            _loc3_ = _root.game[_loc11_];
            if(_loc3_.id == _loc4_[_loc2_].id)
            {
               _loc3_.x = _loc4_[_loc2_].x;
               _loc3_.y = _loc4_[_loc2_].y;
               _loc3_.xSpeed = _loc4_[_loc2_].xSpeed;
               _loc3_.ySpeed = _loc4_[_loc2_].ySpeed;
               _loc3_.lifetime = _loc4_[_loc2_].lifetime;
               _loc6_ = true;
               break;
            }
         }
      }
      if(!_loc6_)
      {
         unsynchedSlaveBullets.push(_loc4_[_loc2_]);
      }
      _loc2_ = _loc2_ + 1;
   }
}
function sendKillToSlaves(weapon, id, killer, victim)
{
   var _loc4_ = new XML();
   var _loc3_ = new XMLNode(1,"message");
   _loc3_.attributes.type = "updateslaves";
   var _loc7_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc3_.attributes.id = _loc7_;
   _loc4_.appendChild(_loc3_);
   var _loc5_ = new XMLNode(1,"data");
   _loc3_.appendChild(_loc5_);
   var _loc2_ = new XMLNode(1,"kill");
   _loc2_.attributes.weapon = weapon;
   _loc2_.attributes.id = id;
   _loc2_.attributes.killer = killer;
   _loc2_.attributes.victim = victim;
   var _loc6_ = new XMLNode(3,"kill:" + Base64.Encode(_loc2_.toString()));
   _loc5_.appendChild(_loc6_);
   connection.send(_loc4_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc4_);
   }
}
function sendKillToServer(weapon, killer, victim)
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "addkill";
   var _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc6_;
   _loc3_.appendChild(_loc2_);
   var _loc4_ = new XMLNode(1,"killerplayerid");
   _loc2_.appendChild(_loc4_);
   _loc4_.appendChild(new XMLNode(3,killer));
   var _loc5_ = new XMLNode(1,"victimplayerid");
   _loc2_.appendChild(_loc5_);
   _loc5_.appendChild(new XMLNode(3,victim));
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function spawnCrate(pos, rot, weapon)
{
   if(_root.settingsActiveWeapons.length == 0)
   {
      return undefined;
   }
   _root.numberOfCrates = _root.numberOfCrates + 1;
   if(_root.soundOn)
   {
      _root.soundCrate.start();
   }
   var _loc4_ = _root.game.mazebg.attachMovie("crate","crate" + _root.reachable[pos].x + "-" + _root.reachable[pos].y,_root.game.mazebg.getNextHighestDepth());
   _loc4_._x = (_root.reachable[pos].x + 0.5) * _root.SCALE;
   _loc4_._y = (_root.reachable[pos].y + 0.5) * _root.SCALE;
   _loc4_.targetScale = _root.SCALE * 1.5;
   _loc4_._rotation = rot;
   _loc4_._xscale = 0;
   _loc4_._yscale = 0;
   _loc4_.scaleSpeed = _root.SCALE / 5;
   _loc4_.scaleSpeedDiff = _root.SCALE / 20;
   _loc4_.landed = false;
   _loc4_.id = "crate" + _root.reachable[pos].x + "-" + _root.reachable[pos].y;
   var _loc3_ = 0;
   while(_loc3_ < _root.NUMBEROFPUFFCLOUDS)
   {
      _root.game.mazebg.createEmptyMovieClip("puff" + _root.numberOfCrates + "-" + _loc3_,_root.game.mazebg.getNextHighestDepth());
      s = _root.game.mazebg["puff" + _root.numberOfCrates + "-" + _loc3_];
      s.lineStyle(15 * (_root.SCALE / 50),8947848 + Math.random() * 16777215,40 + random(20));
      s.moveTo(0,0);
      s.lineTo(0,1);
      s.xspeed = (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.yspeed = (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.x = _loc4_._x + s.xspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.y = _loc4_._y + s.yspeed * (Math.random() * 3 + 1) + (Math.random() * 2 - 1) * (_root.SCALE / 50);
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
         this._alpha -= 8 - Math.random() * 5;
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
   _loc4_.gotoAndStop(_root.settingsActiveWeapons[weapon]);
   _loc4_.weapon = _root.settingsActiveWeapons[weapon];
   _loc4_.pos = pos;
   _root.reachable[pos].used = true;
}
function sendCrateSpawnToSlaves(pos, rot, weapon)
{
   var _loc4_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "updateslaves";
   var _loc7_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc7_;
   _loc4_.appendChild(_loc2_);
   var _loc5_ = new XMLNode(1,"data");
   _loc2_.appendChild(_loc5_);
   var _loc3_ = new XMLNode(1,"crate");
   _loc3_.attributes.pos = pos;
   _loc3_.attributes.rot = rot;
   _loc3_.attributes.weapon = weapon;
   var _loc6_ = new XMLNode(3,"crate:" + Base64.Encode(_loc3_.toString()));
   _loc5_.appendChild(_loc6_);
   connection.send(_loc4_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc4_);
   }
}
function spawnSlaveCrate(crateXML)
{
   var _loc1_ = crateXML.firstChild;
   spawnCrate(parseInt(_loc1_.attributes.pos),parseInt(_loc1_.attributes.rot),parseInt(_loc1_.attributes.weapon));
}
function sendWeaponToSlaves(weapon, id, player)
{
   var _loc4_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "updateslaves";
   var _loc7_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc7_;
   _loc4_.appendChild(_loc2_);
   var _loc5_ = new XMLNode(1,"data");
   _loc2_.appendChild(_loc5_);
   var _loc3_ = new XMLNode(1,"weapon");
   _loc3_.attributes.weapon = weapon;
   _loc3_.attributes.id = id;
   _loc3_.attributes.player = player;
   var _loc6_ = new XMLNode(3,"weapon:" + Base64.Encode(_loc3_.toString()));
   _loc5_.appendChild(_loc6_);
   connection.send(_loc4_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc4_);
   }
}
function setSlaveWeapon(weaponXML)
{
   var _loc3_ = weaponXML.firstChild;
   owner = _root.game["tank" + parseInt(_loc3_.attributes.player)];
   if(_root.soundOn)
   {
      _root.soundClick.start();
   }
   setWeapon(owner,_loc3_.attributes.weapon);
   var _loc2_;
   for(var _loc4_ in _root.game.mazebg)
   {
      if(_loc4_.indexOf("crate") == 0)
      {
         _loc2_ = _root.game.mazebg[_loc4_];
         if(_loc2_.id == _loc3_.attributes.id)
         {
            _loc2_.removeMovieClip();
         }
      }
   }
}
function killPlayer(killXML)
{
   var _loc5_ = killXML.firstChild;
   var _loc3_;
   var _loc4_;
   var _loc2_;
   switch(_loc5_.attributes.weapon)
   {
      case "bullet":
         for(var _loc6_ in _root.game)
         {
            if(_loc6_.indexOf("bullet") == 0)
            {
               _loc3_ = _root.game[_loc6_];
               if(_loc3_.id == _loc5_.attributes.id)
               {
                  _loc3_.removeMovieClip();
               }
            }
            else if(_loc6_.indexOf("tank") == 0)
            {
               _loc4_ = _root.game[_loc6_];
               if(_loc4_.username == _loc5_.attributes.killer)
               {
                  _loc4_.bulletsFired = _loc4_.bulletsFired - 1;
               }
            }
         }
         break;
         destroyTank(parseInt(_loc5_.attributes.victim));
      case "laser":
         for(_loc6_ in _root.game)
         {
            if(_loc6_.indexOf("laser") == 0)
            {
               _loc2_ = _root.game[_loc6_];
               if(_loc2_.id == _loc5_.attributes.id)
               {
                  _loc2_.lifetime = 1;
               }
            }
         }
         destroyTank(parseInt(_loc5_.attributes.victim));
      default:
         return;
   }
}
function sendRoundEndedToSlaves(winner)
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "updateslaves";
   var _loc7_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc7_;
   _loc3_.appendChild(_loc2_);
   var _loc5_ = new XMLNode(1,"data");
   _loc2_.appendChild(_loc5_);
   var _loc4_ = new XMLNode(1,"winnerplayerid");
   _loc4_.appendChild(new XMLNode(3,winner));
   var _loc6_ = new XMLNode(3,"roundended:" + Base64.Encode(_loc4_.toString()));
   _loc5_.appendChild(_loc6_);
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function sendRoundEndedToServer(winner, experience)
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "roundended";
   var _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc6_;
   _loc3_.appendChild(_loc2_);
   var _loc5_ = new XMLNode(1,"winnerplayerid");
   _loc5_.appendChild(new XMLNode(3,winner));
   _loc2_.appendChild(_loc5_);
   var _loc4_ = new XMLNode(1,"winnerexperience");
   _loc4_.appendChild(new XMLNode(3,String(experience)));
   _loc2_.appendChild(_loc4_);
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function sendLeaveGameToServer()
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "leavegame";
   var _loc4_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc4_;
   _loc3_.appendChild(_loc2_);
   UNANSWEREDREQUESTS[_loc4_] = "leavegame";
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function cleanUpRound()
{
   _root.game.removeMovieClip();
   _root.scopeCross.removeMovieClip();
   _root.scopeCircle.removeMovieClip();
   unsynchedSlaveBullets = new Array();
   oldBulletSpeeds = new Object();
}
function sendCleanUpRoundToSlaves()
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "updateslaves";
   var _loc6_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc6_;
   _loc3_.appendChild(_loc2_);
   var _loc4_ = new XMLNode(1,"data");
   _loc2_.appendChild(_loc4_);
   var _loc7_ = new XMLNode(1,"dummy");
   var _loc5_ = new XMLNode(3,"cleanup:" + Base64.Encode(_loc7_.toString()));
   _loc4_.appendChild(_loc5_);
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
}
function insertWaitingIcon(messageLabel)
{
   var _loc3_ = _root.attachMovie("multiplayerInfo","waitingIcon",_root.getNextHighestDepth());
   _loc3_.gotoAndStop(messageLabel);
   _loc3_._x = Stage.width / 2 - _loc3_._width / 2 + 20;
   _loc3_._y = Stage.height / 2;
   _loc3_._alpha = -30;
   _loc3_.remove = false;
   _loc3_.balls._rotation = 0;
   _loc3_.onEnterFrame = function()
   {
      this.balls._rotation += 4;
      if(this.remove)
      {
         this._alpha -= 10;
         if(this._alpha <= 0)
         {
            this.removeMovieClip();
         }
      }
      else if(this._alpha < 100)
      {
         this._alpha += 10;
      }
   };
}
function removeWaitingIcon()
{
   _root.waitingIcon.remove = true;
}
function insertChatPanel()
{
   var _loc2_ = _root.attachMovie("chatPanel","chatPanel",_root.getNextHighestDepth());
   _loc2_._x = Stage.width / 2;
   _loc2_._y = Stage.height / 2;
   _loc2_.initialScale = _loc2_._xscale;
   _loc2_.targetScale = _loc2_._xscale;
   _loc2_._xscale = 0;
   _loc2_._yscale = 0;
}
function removeChatPanel()
{
   _root.chatPanel.remove = true;
}
function insertRandomGamePanel()
{
   var _loc2_ = _root.attachMovie("randomGamePanel","randomGamePanel",_root.getNextHighestDepth());
   _loc2_._x = 356 - NUMBEROFGAMES * GAMEPREVIEWWIDTH / 2;
   _loc2_._y = 160;
   _loc2_.buttonIndex = 1;
   _loc2_.button.gotoAndStop(_loc2_.buttonIndex);
   _loc2_.initialScale = _loc2_._xscale;
   _loc2_.targetScale = _loc2_._xscale;
   _loc2_._xscale = 0;
   _loc2_._yscale = 0;
}
function removeRandomGamePanel()
{
   _root.randomGamePanel.remove = true;
}
function insertCreateGamePanel()
{
   var _loc2_ = _root.attachMovie("newGamePanel","newGamePanel",_root.getNextHighestDepth());
   _loc2_._x = Stage.width * 0.5;
   _loc2_._y = 336;
   _loc2_.button.gotoAndStop(1);
   _loc2_.initialScale = _loc2_._xscale;
   _loc2_.targetScale = _loc2_._xscale;
   _loc2_._xscale = 0;
   _loc2_._yscale = 0;
}
function removeCreateGamePanel()
{
   _root.newGamePanel.remove = true;
}
function insertVariousUI()
{
   selectGameHeadline = _root.attachMovie("selectGame","selectGame",_root.getNextHighestDepth());
   selectGameHeadline.swapDepths(0);
   selectGameHeadline._x = 356;
   selectGameHeadline._y = 68;
   flagAndTextLine = _root.attachMovie("flagAndTextPanel","flagAndTextPanel",_root.getNextHighestDepth());
   flagAndTextLine._x = Stage.width * 0.5;
   flagAndTextLine._y = 475;
   flagAndTextLine.flag.gotoAndStop(_root.SELECTEDCOUNTRY);
   flagAndTextLine.message.text = "You are connected to " + _root.SELECTEDCOUNTRY + " (" + _root.CURRENTGAMESONSERVER + " game" + (_root.CURRENTGAMESONSERVER != 1 ? "s" : "") + ")";
   var _loc3_ = _root.PINGS[_root.SELECTEDHOST];
   var _loc2_ = _loc3_.pingIn - _loc3_.pingOut;
   if(_loc2_ < 40)
   {
      flagAndTextLine.latency.gotoAndStop(1);
   }
   else if(_loc2_ < 100)
   {
      flagAndTextLine.latency.gotoAndStop(2);
   }
   else if(_loc2_ < 200)
   {
      flagAndTextLine.latency.gotoAndStop(3);
   }
   else
   {
      flagAndTextLine.latency.gotoAndStop(4);
   }
}
function removeVariousUI()
{
   _root.selectGame.removeMovieClip();
   _root.flagAndTextPanel.removeMovieClip();
}
function insertCountdownPanel(counterValue)
{
   var _loc2_ = _root.attachMovie("countdownPanel","countdownPanel" + counterValue,_root.getNextHighestDepth());
   _loc2_._x = Stage.width * 0.5;
   _loc2_._y = Stage.height * 0.5;
   _loc2_._xscale = 100;
   _loc2_._yscale = 100;
   _loc2_.background.gotoAndStop(random(3) + 1);
   _loc2_.countdownText.text = counterValue;
}
function getGameWithId(id)
{
   for($game in _root)
   {
      if(_root[$game]._name.substr(0,4) == "game")
      {
         if(_root[$game].gameId == id)
         {
            return _root[$game];
         }
      }
   }
   return null;
}
function checkForId(id, states)
{
   var _loc1_ = 0;
   while(_loc1_ < states.length)
   {
      if(id == states[_loc1_].firstChild.firstChild.nodeValue)
      {
         return true;
      }
      _loc1_ = _loc1_ + 1;
   }
   return false;
}
function insertGamePanel(num, gameState, randomPanelVisible)
{
   var _loc2_ = _root.attachMovie("gamePanel","game" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc2_._x = 356 - (NUMBEROFGAMES - (!randomPanelVisible ? 1 : 0)) * GAMEPREVIEWWIDTH / 2 + num * GAMEPREVIEWWIDTH;
   _loc2_._y = 160;
   _loc2_.gameId = gameState.firstChild.firstChild.nodeValue;
   _loc2_.buttonIndex = 1;
   _loc2_.button.gotoAndStop(_loc2_.buttonIndex);
   _loc2_.tank0._visible = false;
   _loc2_.tank1._visible = false;
   _loc2_.tank2._visible = false;
   _loc2_.tank3._visible = false;
   _loc2_.lock._visible = false;
   _loc2_.help._visible = false;
   _loc2_.initialScale = _loc2_._xscale;
   _loc2_.targetScale = _loc2_._xscale;
   _loc2_._xscale = 0;
   _loc2_._yscale = 0;
   _loc2_.initialGameState = gameState;
}
function removeGamePanels()
{
   for($game in _root)
   {
      if(_root[$game]._name.substr(0,4) == "game")
      {
         _root[$game].remove = true;
         _root[$game] = null;
      }
   }
   _root.newGamePanel.remove = true;
   _root.randomGamePanel.remove = true;
}
function updateGamePanels(node, randomPanelVisible)
{
   var _loc4_ = !node.hasChildNodes() ? new Array() : node.childNodes;
   NUMBEROFGAMES = Math.min(_loc4_.length,3);
   var _loc2_ = 0;
   var _loc3_;
   while(_loc2_ < _loc4_.length)
   {
      trace(_loc2_ + ": " + _loc4_[_loc2_].firstChild.firstChild.nodeValue);
      _loc3_ = getGameWithId(_loc4_[_loc2_].firstChild.firstChild.nodeValue);
      if(_loc3_ != null && _loc3_.targetScale != 0)
      {
         _loc3_.initialX = 356 - (NUMBEROFGAMES - (!randomPanelVisible ? 1 : 0)) * GAMEPREVIEWWIDTH / 2 + (_loc2_ + (!randomPanelVisible ? 0 : 1)) * GAMEPREVIEWWIDTH;
         _loc3_.initialY = 160;
         _loc3_.updateInfo(_loc4_[_loc2_]);
      }
      else if(_loc2_ < NUMBEROFGAMES && (_loc3_ == null || _loc3_.targetScale != 0))
      {
         insertGamePanel(_loc2_ + (!randomPanelVisible ? 0 : 1),_loc4_[_loc2_],randomPanelVisible);
      }
      _loc2_ = _loc2_ + 1;
   }
   for($game in _root)
   {
      if(_root[$game]._name.substr(0,4) == "game")
      {
         if(!checkForId(_root[$game].gameId,_loc4_))
         {
            _root[$game].remove = true;
            _root[$game] = null;
         }
      }
   }
   _root.randomGamePanel.initialX = 356 - NUMBEROFGAMES * GAMEPREVIEWWIDTH / 2;
}
function getScoreboardWithId(id)
{
   for($scoreboard in _root)
   {
      if(_root[$scoreboard]._name.substr(0,10) == "scoreboard")
      {
         if(_root[$scoreboard].playerId == id)
         {
            return _root[$scoreboard];
         }
      }
   }
   return null;
}
function createScoreboard(num, playerState)
{
   var _loc2_ = _root.attachMovie("scoreboardPanel","scoreboard" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc2_.scoreboard.score.text = _loc2_.scoreboard.score.text;
   var _loc3_ = 70.8;
   _loc2_.scoreboard.score.autoSize = "left";
   _loc2_.scoreboard.score._x = _loc3_ / 2 - 5;
   _loc2_._x = 0;
   _loc2_._y = 0;
   _loc2_.scoreboard._x = MOVIEWIDTH / 2 - (NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH / 2 + num * SCOREBOARDWIDTH;
   _loc2_.scoreboard._y = MOVIEHEIGHT - 25;
   _loc2_.scoreboard._xscale = 0;
   _loc2_.scoreboard._yscale = 0;
   _loc2_.desiredX = _loc2_.scoreboard._x;
   _loc2_.desiredY = _loc2_.scoreboard._y;
   _loc2_.x = _loc2_.scoreboard._x;
   _loc2_.y = _loc2_.scoreboard._y;
   _loc2_.playerId = playerState.childNodes[0].firstChild.nodeValue;
   PLAYERS[_loc2_.playerId].scoreboardPanel = _loc2_;
   _loc2_.initialPlayerState = playerState;
   _loc2_.targetScale = 100;
   _loc2_.scaleSpeed = 0;
   _loc2_.removeCount = 5;
   return _loc2_;
}
function removeScoreboards()
{
   for($scoreboard in _root)
   {
      if(_root[$scoreboard]._name.substr(0,10) == "scoreboard")
      {
         _root[$scoreboard].targetScale = 0;
         _root[$scoreboard] = null;
      }
   }
}
function updateScoreboards(activeNode, queuedNode)
{
   var _loc5_ = !activeNode.hasChildNodes() ? new Array() : activeNode.childNodes;
   var _loc4_ = !queuedNode.hasChildNodes() ? new Array() : queuedNode.childNodes;
   NUMBEROFSCOREBOARDS = _loc5_.length + _loc4_.length;
   var _loc6_ = 0;
   var _loc3_ = 0;
   var _loc2_;
   while(_loc3_ < _loc5_.length)
   {
      trace("Active " + _loc3_ + ": " + _loc5_[_loc3_].firstChild.firstChild.nodeValue);
      _loc2_ = getScoreboardWithId(_loc5_[_loc3_].firstChild.firstChild.nodeValue);
      if(_loc2_ != null && _loc2_.targetScale != 0)
      {
         _loc2_.desiredX = MOVIEWIDTH / 2 - (NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH / 2 + _loc6_ * SCOREBOARDWIDTH;
         _loc2_.updateInfo(_loc5_[_loc3_]);
      }
      else
      {
         createScoreboard(_loc6_,_loc5_[_loc3_]);
      }
      _loc6_ = _loc6_ + 1;
      _loc3_ = _loc3_ + 1;
   }
   _loc3_ = 0;
   while(_loc3_ < _loc4_.length)
   {
      trace("Queued " + _loc3_ + ": " + _loc4_[_loc3_].firstChild.firstChild.nodeValue);
      _loc2_ = getScoreboardWithId(_loc4_[_loc3_].firstChild.firstChild.nodeValue);
      if(_loc2_ != null && _loc2_.targetScale != 0)
      {
         _loc2_.desiredX = MOVIEWIDTH / 2 - (NUMBEROFSCOREBOARDS - 1) * SCOREBOARDWIDTH / 2 + _loc6_ * SCOREBOARDWIDTH;
         _loc2_.updateInfo(_loc4_[_loc3_]);
      }
      else
      {
         newScoreboard = createScoreboard(_loc6_,_loc4_[_loc3_]);
      }
      _loc6_ = _loc6_ + 1;
      _loc3_ = _loc3_ + 1;
   }
   for($scoreboard in _root)
   {
      if(_root[$scoreboard]._name.substr(0,10) == "scoreboard")
      {
         if(!checkForId(_root[$scoreboard].playerId,_loc5_) && !checkForId(_root[$scoreboard].playerId,_loc4_))
         {
            _root[$scoreboard].targetScale = 0;
            _root[$scoreboard] = null;
         }
      }
   }
}
function sendMazeToSlaves(maze, tanks)
{
   mazeString = "";
   var _loc2_ = 0;
   var _loc4_;
   while(_loc2_ < maze[0].length)
   {
      _loc4_ = 0;
      while(_loc4_ < maze.length)
      {
         mazeString += maze[_loc4_][_loc2_][0];
         mazeString += maze[_loc4_][_loc2_][1];
         mazeString += maze[_loc4_][_loc2_][2];
         _loc4_ = _loc4_ + 1;
      }
      _loc2_ = _loc2_ + 1;
   }
   var _loc10_ = new XML();
   var _loc9_ = new XMLNode(1,"message");
   _loc9_.attributes.type = "updateslaves";
   var _loc13_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc9_.attributes.id = _loc13_;
   _loc10_.appendChild(_loc9_);
   var _loc11_ = new XMLNode(1,"data");
   _loc9_.appendChild(_loc11_);
   var _loc8_ = new XMLNode(1,"maze");
   _loc8_.attributes.width = maze.length;
   _loc8_.attributes.height = maze[0].length;
   _loc8_.appendChild(new XMLNode(3,mazeString));
   var _loc7_ = new XMLNode(1,"tanks");
   _loc4_ = 0;
   var _loc5_;
   while(_loc4_ < tanks.length)
   {
      _loc5_ = new XMLNode(1,"tank");
      _loc5_.attributes.x = tanks[_loc4_].x;
      _loc5_.attributes.y = tanks[_loc4_].y;
      _loc5_.attributes.rot = tanks[_loc4_].rot;
      _loc5_.attributes.id = tanks[_loc4_].id;
      _loc7_.appendChild(_loc5_);
      _loc4_ = _loc4_ + 1;
   }
   _loc8_.appendChild(_loc7_);
   var _loc12_ = new XMLNode(3,"maze:" + Base64.Encode(_loc8_.toString()));
   _loc11_.appendChild(_loc12_);
   connection.send(_loc10_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc10_);
   }
}
function generateMasterMazeAndStartCountdown()
{
   var _loc2_ = new Array(CURRENTACTIVEPLAYERS);
   _root.reachable = new Array();
   maze = setupMasterMaze(_loc2_);
   _root.frozen = true;
   sendMazeToSlaves(maze,_loc2_);
   setupCommonMaze(maze);
   STATE = 8;
   _root.countdownValue = 3;
   _root.countdownId = setInterval(doCountdown,500);
}
function setupMasterMaze(tanks)
{
   var _loc5_ = new Array(tanks.length);
   var _loc3_ = 0;
   for(var _loc10_ in PLAYERS)
   {
      _loc5_[_loc3_] = _loc10_;
      _loc3_ = _loc3_ + 1;
   }
   while(_root.reachable.length < 2 * CURRENTACTIVEPLAYERS)
   {
      WIDTH = Math.floor(random(9)) + 4;
      HEIGHT = Math.floor(random(7)) + 4;
      SCALE = Math.min((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125),MOVIEWIDTH / (WIDTH + 0.125));
      maze = createMaze(WIDTH,HEIGHT);
      tanks[0] = {x:Math.floor(Math.random() * WIDTH),y:Math.floor(Math.random() * HEIGHT),rot:Math.floor(Math.random() * 36) * 10,id:_loc5_[0]};
      _root.reachable = calcReachable(maze,tanks[0].x,tanks[0].y);
   }
   _root.reachable[0].used = true;
   _loc3_ = 1;
   var _loc4_;
   while(_loc3_ < CURRENTACTIVEPLAYERS)
   {
      _loc4_ = Math.floor(Math.random() * _root.reachable.length);
      if(_root.reachable[_loc4_].used != true)
      {
         tanks[_loc3_] = {x:_root.reachable[_loc4_].x,y:_root.reachable[_loc4_].y,rot:Math.floor(Math.random() * 36) * 10,id:_loc5_[_loc3_]};
         _root.reachable[_loc4_].used = true;
      }
      else
      {
         _loc3_ = _loc3_ - 1;
      }
      _loc3_ = _loc3_ + 1;
   }
   _loc3_ = 0;
   while(_loc3_ < _root.reachable.length)
   {
      _root.reachable[_loc3_].used = false;
      _loc3_ = _loc3_ + 1;
   }
   _root.numberOfCrates = 0;
   _root.createEmptyMovieClip("game",0);
   drawMaze(maze,SCALE);
   _loc3_ = 0;
   _loc3_ = 0;
   while(_loc3_ < tanks.length)
   {
      setupPlayer(_loc3_,tanks[_loc3_],SCALE);
      _loc3_ = _loc3_ + 1;
   }
   return maze;
}
function setupSlaveMaze(mazeNode)
{
   var _loc12_ = mazeNode.attributes.width;
   var _loc10_ = mazeNode.attributes.height;
   var _loc3_ = new Array(_loc12_);
   var _loc8_ = 0;
   var _loc4_;
   while(_loc8_ < _loc12_)
   {
      _loc3_[_loc8_] = new Array(_loc10_);
      _loc4_ = 0;
      while(_loc4_ < _loc10_)
      {
         _loc3_[_loc8_][_loc4_] = new Array(0,0,0);
         _loc4_ = _loc4_ + 1;
      }
      _loc8_ = _loc8_ + 1;
   }
   var _loc7_ = mazeNode.firstChild.nodeValue;
   var _loc6_ = 0;
   var _loc5_ = 0;
   var _loc2_;
   while(_loc5_ < _loc10_)
   {
      _loc2_ = 0;
      while(_loc2_ < _loc12_)
      {
         if(_loc7_.charAt(_loc6_++) == "1")
         {
            _loc3_[_loc2_][_loc5_][0] = 1;
         }
         if(_loc7_.charAt(_loc6_++) == "1")
         {
            _loc3_[_loc2_][_loc5_][1] = 1;
         }
         if(_loc7_.charAt(_loc6_++) == "1")
         {
            _loc3_[_loc2_][_loc5_][2] = 1;
         }
         _loc2_ = _loc2_ + 1;
      }
      _loc5_ = _loc5_ + 1;
   }
   var _loc11_ = new Array();
   var _loc9_ = mazeNode.childNodes[1];
   _loc8_ = 0;
   while(_loc8_ < _loc9_.childNodes.length)
   {
      _loc11_[_loc8_] = {x:parseInt(_loc9_.childNodes[_loc8_].attributes.x),y:parseInt(_loc9_.childNodes[_loc8_].attributes.y),rot:parseFloat(_loc9_.childNodes[_loc8_].attributes.rot),id:_loc9_.childNodes[_loc8_].attributes.id};
      _loc8_ = _loc8_ + 1;
   }
   _root.reachable = calcReachable(_loc3_,_loc11_[0].x,_loc11_[0].y);
   WIDTH = _loc3_.length;
   HEIGHT = _loc3_[0].length;
   SCALE = Math.min((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125),MOVIEWIDTH / (WIDTH + 0.125));
   _root.createEmptyMovieClip("game",0);
   drawMaze(_loc3_,SCALE);
   _loc8_ = 0;
   while(_loc8_ < _loc11_.length)
   {
      setupPlayer(_loc8_,_loc11_[_loc8_],SCALE);
      _loc8_ = _loc8_ + 1;
   }
   setupCommonMaze(_loc3_);
}
function setupCommonMaze(maze)
{
   var _loc7_ = Math.floor(maze.length * SCALE);
   var _loc6_ = Math.floor(maze[0].length * SCALE);
   var _loc3_ = Math.floor(SCALE / 16);
   var _loc2_ = 1;
   var _loc4_ = _loc7_ + 2 * _loc3_ + 2 * _loc2_;
   var _loc5_ = _loc6_ + 2 * _loc3_ + 2 * _loc2_;
   if(_loc4_ > MOVIEWIDTH)
   {
      _loc4_ = MOVIEWIDTH;
   }
   if(_loc5_ > MOVIEHEIGHT - HEIGHTTOBOTTOM)
   {
      _loc5_ = MOVIEHEIGHT - HEIGHTTOBOTTOM;
   }
   gameX = 10 + _loc3_ + _loc2_ + Math.floor(MOVIEWIDTH / 2 - _loc4_ / 2);
   gameY = 10 + _loc3_ + _loc2_;
   _root.game._x = gameX;
   _root.game._y = gameY;
   _root.TANKS = _root.CURRENTACTIVEPLAYERS;
}
function clearGameState()
{
   PLAYERS = new Object();
   _root.CURRENTACTIVEPLAYERS = 0;
}
function setupGameState(doc)
{
   var _loc3_ = !doc.firstChild.firstChild.hasChildNodes() ? new Array() : doc.firstChild.firstChild.childNodes;
   var _loc4_ = !doc.firstChild.childNodes[1].hasChildNodes() ? new Array() : doc.firstChild.childNodes[1].childNodes;
   _root.CURRENTACTIVEPLAYERS = _loc3_.length;
   var _loc2_ = 0;
   while(_loc2_ < _loc3_.length)
   {
      setupPlayerState(_loc3_[_loc2_].childNodes[0].firstChild.nodeValue,_loc3_[_loc2_].childNodes[1].firstChild.nodeValue,_loc3_[_loc2_].childNodes[2].firstChild.nodeValue,parseInt(_loc3_[_loc2_].childNodes[8].firstChild.nodeValue));
      _loc2_ = _loc2_ + 1;
   }
   _loc2_ = 0;
   while(_loc2_ < _loc4_.length)
   {
      setupPlayerState(_loc4_[_loc2_].childNodes[0].firstChild.nodeValue,_loc4_[_loc2_].childNodes[1].firstChild.nodeValue,_loc4_[_loc2_].childNodes[2].firstChild.nodeValue,parseInt(_loc4_[_loc2_].childNodes[8].firstChild.nodeValue));
      _loc2_ = _loc2_ + 1;
   }
   updateScoreboards(doc.firstChild.firstChild,doc.firstChild.childNodes[1]);
}
function setupPlayerState(id, turretColor, baseColor, experience)
{
   if(PLAYERS[id] == undefined)
   {
      PLAYERS[id] = new Object();
   }
   PLAYERS[id].trac = baseColor;
   PLAYERS[id].turc = turretColor;
   PLAYERS[id].e = experience;
}
function requestAuthenticatedPlayerInfo()
{
   var _loc5_ = new LoadVars();
   _loc5_.onLoad = function(success)
   {
      var _loc4_;
      var _loc3_;
      var _loc5_;
      var _loc7_;
      var _loc6_;
      if(success)
      {
         this.response = _root.decodeMessage(this.r);
         if(this.response.token != undefined)
         {
            _loc4_ = new XML();
            _loc3_ = new XMLNode(1,"message");
            _loc3_.attributes.type = "authenticate";
            _loc5_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
            _loc3_.attributes.id = _loc5_;
            _loc4_.appendChild(_loc3_);
            _loc7_ = new XMLNode(1,"username");
            _loc6_ = new XMLNode(1,"token");
            _loc7_.appendChild(new XMLNode(3,_root.loginInfo.p1n));
            _loc6_.appendChild(new XMLNode(3,this.response.token));
            _loc3_.appendChild(_loc7_);
            _loc3_.appendChild(_loc6_);
            connection.send(_loc4_);
            if(VERBOSE)
            {
               trace("Sending XML: " + _loc4_);
            }
            UNANSWEREDREQUESTS[_loc5_] = "authenticate";
         }
         else
         {
            displayErrorMessage("Server error. Please log out and back in again.");
         }
      }
      else if(DEBUG)
      {
         _loc4_ = new XML();
         _loc3_ = new XMLNode(1,"message");
         _loc3_.attributes.type = "authenticate";
         _loc5_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
         _loc3_.attributes.id = _loc5_;
         _loc4_.appendChild(_loc3_);
         _loc7_ = new XMLNode(1,"username");
         _loc6_ = new XMLNode(1,"token");
         _loc7_.appendChild(new XMLNode(3,_root.loginInfo.p1n));
         _loc6_.appendChild(new XMLNode(3,"LARS"));
         _loc3_.appendChild(_loc7_);
         _loc3_.appendChild(_loc6_);
         connection.send(_loc4_);
         if(VERBOSE)
         {
            trace("Sending XML: " + _loc4_);
         }
         UNANSWEREDREQUESTS[_loc5_] = "authenticate";
      }
      else
      {
         displayErrorMessage("Server error. Please wait a while and try again.");
      }
   };
   _loc5_.load("includes/getUserAuthentication.php?q=" + Base64.Encode(shuffleMessage("username=" + _root.loginInfo.p1n + "&a=" + Math.random() + "&b=" + Math.random())));
}
function requestGames()
{
   var _loc3_ = new XML();
   var _loc2_ = new XMLNode(1,"message");
   _loc2_.attributes.type = "listgames";
   var _loc4_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
   _loc2_.attributes.id = _loc4_;
   _loc3_.appendChild(_loc2_);
   connection.send(_loc3_);
   if(VERBOSE)
   {
      trace("Sending XML: " + _loc3_);
   }
   UNANSWEREDREQUESTS[_loc4_] = "listgames";
}
function checkJoinResult(status, message)
{
   if(status != 1)
   {
      displayErrorMessage(message);
   }
   return status == 1;
}
function setupPlayer(number, info, scale)
{
   var _loc2_ = _root.game.attachMovie("gameTank","tank" + number,_root.game.getNextHighestDepth());
   _loc2_._x = (info.x + 0.5) * scale + _root.game.mazemc._x;
   _loc2_._y = (info.y + 0.5) * scale + _root.game.mazemc._y;
   _loc2_._rotation = info.rot;
   _loc2_._xscale = 0.55 * scale;
   _loc2_._yscale = 0.55 * scale;
   _loc2_.base.gotoAndStop(1);
   _loc2_.turret.gotoAndStop(1);
   var _loc5_ = -1;
   _loc2_.baseColor = parseInt(PLAYERS[info.id].trac);
   _loc2_.turretColor = parseInt(PLAYERS[info.id].turc);
   _loc2_.username = info.id;
   if(info.id == _root.MYID)
   {
      _loc5_ = _root.loginInfo.playerNumToControlNum[0];
      _root.MYTANK = _loc2_;
   }
   PLAYERS[info.id].tank = _loc2_;
   PLAYERS[info.id].turnLeft = false;
   PLAYERS[info.id].forward = false;
   PLAYERS[info.id].turnRight = false;
   PLAYERS[info.id].backup = false;
   PLAYERS[info.id].fire = false;
   attachNameTag(_loc2_,info.id,scale);
   setupControls(_loc2_,_loc5_);
   _loc2_.scoreboard = _root["player" + info.id + "ScoreBoard"];
   var _loc6_ = new Color(_loc2_.base.background);
   _loc6_.setRGB(_loc2_.baseColor);
   _root.setEquipment(_loc2_,"none");
   _root.setWeapon(_loc2_,STARTWEAPON);
}
function attachNameTag(tank, id, scale)
{
   var _loc3_ = _root.game.createEmptyMovieClip("nameTag" + id,_root.game.getNextHighestDepth());
   _loc3_.trackTank = tank;
   _loc3_.lifetime = 75;
   _loc3_.name = _loc3_.createTextField("name",_loc3_.getNextHighestDepth(),0,-20,1,1);
   _loc3_.name.autoSize = "left";
   _loc3_.name.text = id;
   var _loc4_ = new TextFormat();
   _loc4_.bold = true;
   _loc4_.font = "eurostile";
   _loc4_.size = 18;
   _loc4_.color = parseInt(PLAYERS[id].trac);
   _loc3_.name.embedFonts = true;
   _loc3_.name.setTextFormat(_loc4_);
   _loc3_._x = _loc3_.trackTank._x - _loc3_.name._width / 2;
   _loc3_._y = Math.max(10,_loc3_.trackTank._y - 0.55 * scale);
   var _loc5_ = _loc3_.name.filters;
   _loc5_.push(new flash.filters.DropShadowFilter(3,90,0,0.5,5,5));
   _loc3_.name.filters = _loc5_;
   _loc3_.onEnterFrame = function()
   {
      this._x = this.trackTank._x - this.name._width / 2;
      this._y = Math.max(10,this.trackTank._y - 0.55 * scale);
      this.lifetime = this.lifetime - 1;
      if(this.lifetime <= 0)
      {
         this._alpha -= 10;
         if(this._alpha <= 0)
         {
            this.removeMovieClip();
         }
      }
      if(!this.trackTank.alive)
      {
         this.lifetime = 0;
      }
   };
}
function setupControls(tank, controlNumber)
{
   switch(controlNumber)
   {
      case 0:
         tank.KEYTURNLEFT = 83;
         tank.KEYFORWARD = 69;
         tank.KEYTURNRIGHT = 70;
         tank.KEYBACKUP = 68;
         tank.KEYFIRE = 81;
         tank.mouseTank = false;
         break;
      case 1:
         tank.KEYTURNLEFT = 37;
         tank.KEYFORWARD = 38;
         tank.KEYTURNRIGHT = 39;
         tank.KEYBACKUP = 40;
         tank.KEYFIRE = 77;
         tank.mouseTank = false;
         break;
      case 2:
         tank.mouseTank = true;
         Mouse.hide();
         _root.attachMovie("scopeCross","scopeCross",_root.getNextHighestDepth());
         _root.attachMovie("scopeCircle","scopeCircle",_root.getNextHighestDepth());
         deltaX = _root.game.mazemc._xmouse - tank._x;
         deltaY = _root.game.mazemc._ymouse - tank._y;
         deltaLength = Math.sqrt(Math.pow(deltaX,2) + Math.pow(deltaY,2));
         _root.scopeCross._x = _root._xmouse;
         _root.scopeCross._y = _root._ymouse;
         if(deltaLength > 60)
         {
            _root.scopeCircle._x = _root.game._x + tank._x + deltaX / deltaLength * 60;
            _root.scopeCircle._y = _root.game._y + tank._y + deltaY / deltaLength * 60;
         }
         else
         {
            _root.scopeCircle._x = _root._xmouse;
            _root.scopeCircle._y = _root._ymouse;
         }
      default:
         return;
   }
}
function updatePlayer(id, position, deltas)
{
   var _loc7_ = deltas.turnLeft == "true" || deltas.turnRight == "true";
   var _loc8_ = deltas.forward == "true" || deltas.backup == "true";
   var _loc6_ = (PLAYERS[id].tank.x - position.x) * (PLAYERS[id].tank.x - position.x) + (PLAYERS[id].tank.y - position.y) * (PLAYERS[id].tank.y - position.y);
   var _loc5_ = Math.abs(PLAYERS[id].tank._rotation - position.rot);
   if(!_loc8_ || _loc6_ > 25 * (_root.SCALE / 50) * (_root.SCALE / 50))
   {
      PLAYERS[id].tank.x = position.x;
      PLAYERS[id].tank.y = position.y;
   }
   if(!_loc7_ || _loc5_ > 10 && _loc5_ < 350)
   {
      PLAYERS[id].tank._rotation = position.rot;
   }
   PLAYERS[id].turnLeft = deltas.turnLeft == "true";
   PLAYERS[id].forward = deltas.forward == "true";
   PLAYERS[id].turnRight = deltas.turnRight == "true";
   PLAYERS[id].backup = deltas.backup == "true";
   PLAYERS[id].fire = deltas.fire == "true";
}
function createMaze(xsize, ysize)
{
   tempmaze = new Array(xsize + 1);
   var _loc2_ = 0;
   while(_loc2_ < tempmaze.length)
   {
      tempmaze[_loc2_] = new Array(ysize + 1);
      _loc2_ = _loc2_ + 1;
   }
   _loc2_ = 0;
   var _loc1_;
   while(_loc2_ < tempmaze.length)
   {
      _loc1_ = 0;
      while(_loc1_ < tempmaze[_loc2_].length)
      {
         tempmaze[_loc2_][_loc1_] = random(4);
         _loc1_ = _loc1_ + 1;
      }
      _loc2_ = _loc2_ + 1;
   }
   maze = new Array(xsize);
   _loc2_ = 0;
   while(_loc2_ < maze.length)
   {
      maze[_loc2_] = new Array(ysize);
      _loc2_ = _loc2_ + 1;
   }
   _loc2_ = 0;
   var _loc3_;
   var _loc4_;
   while(_loc2_ < maze.length)
   {
      _loc1_ = 0;
      while(_loc1_ < maze[_loc2_].length)
      {
         _loc3_ = tempmaze[_loc2_][_loc1_ + 1] == 2 || tempmaze[_loc2_ + 1][_loc1_ + 1] == 0;
         _loc4_ = tempmaze[_loc2_][_loc1_] == 1 || tempmaze[_loc2_][_loc1_ + 1] == 3;
         maze[_loc2_][_loc1_] = new Array(1,!_loc3_ ? 0 : 1,!_loc4_ ? 0 : 1);
         _loc1_ = _loc1_ + 1;
      }
      _loc2_ = _loc2_ + 1;
   }
   return maze;
}
function calcReachable(maze, startx, starty)
{
   _root.reachableIndex = new Array(maze.length);
   var _loc6_ = 0;
   while(_loc6_ < maze.length)
   {
      _root.reachableIndex[_loc6_] = new Array(maze[_loc6_].length);
      _loc6_ = _loc6_ + 1;
   }
   var _loc4_ = new Array();
   var _loc7_ = new Array();
   var _loc5_ = new Array();
   _loc5_.push({x:startx,y:starty});
   var _loc2_;
   while(_loc5_.length > 0)
   {
      _loc2_ = _loc5_.pop();
      reachableIndex[_loc2_.x][_loc2_.y] = _loc7_.length;
      _loc7_.push(_loc2_);
      _loc4_[_loc2_.x + _loc2_.y * maze.length] = true;
      if(maze[_loc2_.x][_loc2_.y][2] == 0 && _loc2_.x > 0)
      {
         if(_loc4_[_loc2_.x - 1 + _loc2_.y * maze.length] == undefined)
         {
            _loc4_[_loc2_.x - 1 + _loc2_.y * maze.length] = true;
            _loc5_.push({x:_loc2_.x - 1,y:_loc2_.y});
         }
      }
      if(maze[_loc2_.x + 1][_loc2_.y][2] == 0 && _loc2_.x < maze.length - 1)
      {
         if(_loc4_[_loc2_.x + 1 + _loc2_.y * maze.length] == undefined)
         {
            _loc4_[_loc2_.x + 1 + _loc2_.y * maze.length] = true;
            _loc5_.push({x:_loc2_.x + 1,y:_loc2_.y});
         }
      }
      if(maze[_loc2_.x][_loc2_.y - 1][1] == 0 && _loc2_.y > 0)
      {
         if(_loc4_[_loc2_.x + (_loc2_.y - 1) * maze.length] == undefined)
         {
            _loc4_[_loc2_.x + (_loc2_.y - 1) * maze.length] = true;
            _loc5_.push({x:_loc2_.x,y:_loc2_.y - 1});
         }
      }
      if(maze[_loc2_.x][_loc2_.y][1] == 0 && _loc2_.y < maze[_loc2_.x].length - 1)
      {
         if(_loc4_[_loc2_.x + (_loc2_.y + 1) * maze.length] == undefined)
         {
            _loc4_[_loc2_.x + (_loc2_.y + 1) * maze.length] = true;
            _loc5_.push({x:_loc2_.x,y:_loc2_.y + 1});
         }
      }
   }
   return _loc7_;
}
function drawMaze(maze, scale)
{
   _root.game.createEmptyMovieClip("mazebg",-1000);
   _root.game.createEmptyMovieClip("mazemc",_root.game.getNextHighestDepth());
   var mazeWidth = Math.floor(maze.length * scale);
   var mazeHeight = Math.floor(maze[0].length * scale);
   var lineThickness = Math.floor(scale / 16);
   var edgeThickness = 1;
   with(_root.game.mazebg)
   {
      lineStyle(undefined,0,100,true,"normal","square","square");
      var x = 0;
      while(x < maze.length)
      {
         var y = 0;
         while(y < maze[x].length)
         {
            if(maze[x][y][0] != 0)
            {
               moveTo(Math.floor(x * scale) - lineThickness - edgeThickness,Math.floor(y * scale) - lineThickness - edgeThickness);
               beginFill(0,100);
               lineTo(Math.floor((x + 1) * scale) + lineThickness + edgeThickness,Math.floor(y * scale) - lineThickness - edgeThickness);
               lineTo(Math.floor((x + 1) * scale) + lineThickness + edgeThickness,Math.floor((y + 1) * scale) + lineThickness + edgeThickness);
               lineTo(Math.floor(x * scale) - lineThickness - edgeThickness,Math.floor((y + 1) * scale) + lineThickness + edgeThickness);
               endFill();
            }
            y++;
         }
         x++;
      }
      lineStyle(undefined,0,100,true,"normal","square","square");
      var x = 0;
      while(x < maze.length)
      {
         var y = 0;
         while(y < maze[x].length)
         {
            if(maze[x][y][0] != 0)
            {
               moveTo(Math.floor(x * scale),Math.floor(y * scale));
               beginFill(15132390,100);
               lineTo(Math.floor((x + 1) * scale),Math.floor(y * scale));
               lineTo(Math.floor((x + 1) * scale),Math.floor((y + 1) * scale));
               lineTo(Math.floor(x * scale),Math.floor((y + 1) * scale));
               endFill();
            }
            y++;
         }
         x++;
      }
   }
   with(_root.game.mazemc)
   {
      lineStyle(2 * lineThickness,5066061,100,true,"normal","square","square");
      var x = 0;
      while(x < maze.length)
      {
         var y = 0;
         while(y < maze[x].length)
         {
            moveTo(Math.floor(x * scale),Math.floor((y + 1) * scale));
            if(maze[x][y][1] != 0)
            {
               lineTo(Math.floor((x + 1) * scale),Math.floor((y + 1) * scale));
            }
            moveTo(Math.floor(x * scale),Math.floor(y * scale));
            if(maze[x][y][2] != 0)
            {
               lineTo(Math.floor(x * scale),Math.floor((y + 1) * scale));
            }
            y++;
         }
         x++;
      }
      var x = 0;
      while(x < maze.length)
      {
         if(maze[x][0][0] != 0)
         {
            moveTo(Math.floor(x * scale),0);
            lineTo(Math.floor((x + 1) * scale),0);
         }
         if(maze[x][maze[x].length - 1][0] != 0)
         {
            moveTo(Math.floor(x * scale),Math.floor(maze[x].length * scale));
            lineTo(Math.floor((x + 1) * scale),Math.floor(maze[x].length * scale));
         }
         x++;
      }
      var y = 0;
      while(y < maze[0].length)
      {
         if(maze[0][y][0] != 0)
         {
            moveTo(0,Math.floor((y + 1) * scale));
            lineTo(0,Math.floor(y * scale));
         }
         if(maze[maze.length - 1][y][0] != 0)
         {
            moveTo(Math.floor(maze.length * scale),Math.floor((y + 1) * scale));
            lineTo(Math.floor(maze.length * scale),Math.floor(y * scale));
         }
         y++;
      }
   }
}
function destroyTank(number)
{
   if(_root.soundOn)
   {
      _root.soundExplosion.start();
      _root.soundExplosion2.start();
   }
   _root.game["tank" + number].alive = false;
   _root.game["tank" + number]._visible = false;
   _root.endCount = _root.NUMBEROFFRAMESBEFOREEND;
   _root.shake = Math.min(_root.MAXSHAKE,_root.shake + 7);
   var _loc5_ = 0;
   while(_loc5_ < _root.NUMBEROFSMOKECLOUDS)
   {
      _root.game.createEmptyMovieClip("smoke" + number + "-" + _loc5_,_root.game.getNextHighestDepth());
      s = _root.game["smoke" + number + "-" + _loc5_];
      s.lineStyle(15 * (_root.SCALE / 50),Math.round(random(4)) * 1118481,40 + random(20));
      s.moveTo(0,0);
      s.lineTo(0,1);
      s.xspeed = (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.yspeed = (Math.random() * 2 - 1) * (_root.SCALE / 50);
      s.x = _root.game["tank" + number]._x + s.xspeed * (random(6) + 1) + (random(2) - 1) * (_root.SCALE / 50);
      s.y = _root.game["tank" + number]._y + s.yspeed * (random(6) + 1) + (random(2) - 1) * (_root.SCALE / 50);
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
         this._alpha -= 3 - Math.random() * 2;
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
      _loc5_ = _loc5_ + 1;
   }
   _loc5_ = 0;
   while(_loc5_ < _root.NUMBEROFFRAGMENTS)
   {
      _root.game.mazebg.createEmptyMovieClip("fragment" + number + "-" + _loc5_,_root.game.mazebg.getNextHighestDepth());
      f = _root.game.mazebg["fragment" + number + "-" + _loc5_];
      dir = Math.random() * 3.141593 * 2;
      speed = Math.random() * 3 + 1;
      f.xspeed = Math.cos(dir) * (speed / 1.5) * (_root.SCALE / 50);
      f.yspeed = Math.sin(dir) * (speed / 1.5) * (_root.SCALE / 50);
      f.rotspeed = Math.random() * 120 - 60;
      f.active = true;
      f.smokenamebase = "smoke-fragment" + number + "-" + _loc5_;
      f.smokecounter = 0;
      f.hitPoints = new Array();
      f.lineStyle(1,0,100,false,"none");
      if(Math.random() > 0.4)
      {
         f.beginFill(_root.game["tank" + number].baseColor,100);
      }
      else
      {
         f.beginFill(_root.game["tank" + number].turretColor,100);
      }
      point1 = {x:random(10) - 5,y:random(10) - 5};
      point2 = {x:random(10) - 5,y:random(10) - 5};
      point3 = {x:random(10) - 5,y:random(10) - 5};
      point4 = {x:random(10) - 5,y:random(10) - 5};
      center = {x:(point1.x + point2.x + point3.x + point4.x) / 4,y:(point1.y + point2.y + point3.y + point4.y) / 4};
      f.moveTo((point1.x - center.x) * (_root.SCALE / 50),(point1.y - center.y) * (_root.SCALE / 50));
      f.lineTo((point2.x - center.x) * (_root.SCALE / 50),(point2.y - center.y) * (_root.SCALE / 50));
      f.hitPoints.push({x:(point2.x - center.x) * (_root.SCALE / 50),y:(point2.y - center.y) * (_root.SCALE / 50)});
      f.lineTo((point3.x - center.x) * (_root.SCALE / 50),(point3.y - center.y) * (_root.SCALE / 50));
      f.hitPoints.push({x:(point3.x - center.x) * (_root.SCALE / 50),y:(point3.y - center.y) * (_root.SCALE / 50)});
      f.lineTo((point4.x - center.x) * (_root.SCALE / 50),(point4.y - center.y) * (_root.SCALE / 50));
      f.hitPoints.push({x:(point4.x - center.x) * (_root.SCALE / 50),y:(point4.y - center.y) * (_root.SCALE / 50)});
      f.lineTo((point1.x - center.x) * (_root.SCALE / 50),(point1.y - center.y) * (_root.SCALE / 50));
      f.hitPoints.push({x:(point1.x - center.x) * (_root.SCALE / 50),y:(point1.y - center.y) * (_root.SCALE / 50)});
      f.endFill();
      f.spawnCounter = 0;
      f.x = _root.game["tank" + number]._x + f.xspeed * (random(5) + 2);
      f.y = _root.game["tank" + number]._y + f.yspeed * (random(5) + 2);
      f._x = f.x;
      f._y = f.y;
      f._rotation = random(360);
      f.onEnterFrame = function()
      {
         if(_root.frozen)
         {
            return undefined;
         }
         if(this.active)
         {
            this.spawnCounter = this.spawnCounter + 1;
            if(this.spawnCounter % 3)
            {
               _root.game.createEmptyMovieClip(this.smokenamebase + "-" + this.smokecounter,_root.game.getNextHighestDepth());
               s = _root.game[this.smokenamebase + "-" + this.smokecounter];
               this.smokecounter = this.smokecounter + 1;
               s.lineStyle(3 * (_root.SCALE / 50),Math.round(random(4)) * 1118481,30);
               s.moveTo(0,0);
               s.lineTo(0,1);
               s.xspeed = (Math.random() - 0.5) * (_root.SCALE / 50);
               s.yspeed = (Math.random() - 0.5) * (_root.SCALE / 50);
               s.x = this._x;
               s.y = this._y;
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
                  this._alpha -= 3 - Math.random() * 3;
                  this.xspeed *= 0.9;
                  this.yspeed *= 0.9;
                  this.x += this.xspeed;
                  this.y += this.yspeed;
                  this._x = this.x;
                  this._y = this.y;
                  if(this._alpha <= 0)
                  {
                     this.removeMovieClip();
                  }
               };
            }
            this.x += this.xspeed;
            this.y += this.yspeed;
            this._x = this.x;
            this._y = this.y;
            this.xspeed *= 0.97;
            this.yspeed *= 0.97;
            this.rotspeed *= 0.97;
            this._rotation += this.rotspeed;
            if(this.hitCheck(this.hitPoints))
            {
               this.active = false;
            }
         }
         if(!this.active || Math.abs(this.xspeed) < 0.5 && Math.abs(this.yspeed) < 0.5)
         {
            this._alpha -= 5;
         }
         if(this._alpha <= 0)
         {
            this.active = false;
            this.removeMovieClip();
         }
      };
      f.hitCheck = function(points)
      {
         var _loc3_ = 0;
         while(_loc3_ < points.length)
         {
            point = {x:points[_loc3_].x,y:points[_loc3_].y};
            this.localToGlobal(point);
            if(_root.game.mazemc.hitTest(point.x,point.y,true))
            {
               return true;
            }
            _loc3_ = _loc3_ + 1;
         }
         return false;
      };
      _loc5_ = _loc5_ + 1;
   }
}
function lockedControl(owner, weapon)
{
   if(_root.chatPanel.active && owner.username == _root.MYID)
   {
      return true;
   }
   switch(weapon)
   {
      case "laser":
         return !owner.laserReady;
      case "deathRay":
         return !owner.deathRayReady;
      case "remote":
         return owner.remoteControlling;
      case "elToro":
         return !owner.elToroReady;
      default:
         return false;
   }
}
function weaponReady(owner, weapon)
{
   switch(weapon)
   {
      case "bullet":
         return owner.bulletsFired < _root.settingsMaxBullets;
      case "laser":
         return owner.laserReady;
      case "frag":
         return true;
      case "gatling":
         return owner.gatlingReady;
      case "homing":
         return owner.homingReady;
      case "mine":
         return true;
      case "remote":
         return !owner.remoteControlling;
      case "electric":
         return owner.electricReady;
      case "deathRay":
         return owner.deathRayReady;
      case "elToro":
         return owner.elToroReady;
      default:
         return;
   }
}
function setWeapon(owner, weapon)
{
   owner.currentWeapon = weapon;
   switch(weapon)
   {
      case "bullet":
         owner.turret.gotoAndStop(1);
         owner.hitPointsFront = new Array();
         owner.hitPointsFront[0] = {x:(- owner.base._width) / 2,y:(- owner.base._height) / 2};
         owner.hitPointsFront[1] = {x:(- owner.base._width) / 4,y:(- owner.base._height) / 2};
         owner.hitPointsFront[2] = {x:owner.base._width / 4,y:(- owner.base._height) / 2};
         owner.hitPointsFront[3] = {x:owner.base._width / 2,y:(- owner.base._height) / 2};
         owner.hitPointsFront[4] = {x:(- owner.turret._width) / 6,y:(- owner.turret._height) / 16 * 11};
         owner.hitPointsFront[5] = {x:owner.turret._width / 6,y:(- owner.turret._height) / 16 * 11};
         break;
      case "laser":
         owner.turret.gotoAndStop(5);
         owner.hitPointsFront = new Array();
         owner.hitPointsFront[0] = {x:(- owner.base._width) / 2,y:(- owner.base._height) / 2};
         owner.hitPointsFront[1] = {x:(- owner.base._width) / 2.7,y:(- owner.base._height) / 2 * 1.2};
         owner.hitPointsFront[2] = {x:owner.base._width / 2.7,y:(- owner.base._height) / 2 * 1.2};
         owner.hitPointsFront[3] = {x:owner.base._width / 2,y:(- owner.base._height) / 2};
         owner.hitPointsFront[4] = {x:(- owner.base._width) / 4,y:(- owner.base._height) / 2 * 1.2};
         owner.hitPointsFront[5] = {x:owner.base._width / 4,y:(- owner.base._height) / 2 * 1.2};
         owner.hitPointsFront[6] = {x:0,y:(- owner.turret._height) / 16 * 11.5};
         owner.hitPointsFront[7] = {x:0,y:(- owner.turret._height) / 16 * 9};
         _root.setEquipment(owner,"aimer");
   }
   var _loc3_ = new Color(owner.turret.background);
   _loc3_.setRGB(owner.turretColor);
}
function setEquipment(owner, equ)
{
   owner.equipment.removeMovieClip();
   owner.currentEquipment = equ;
   switch(equ)
   {
      case "none":
      case "aimer":
         owner.equipment = _root.addAimer(owner);
      default:
         return;
   }
}
function fireWeapon(owner, weapon)
{
   if(owner.nextBulletId == undefined)
   {
      owner.nextBulletId = 0;
   }
   trace("Fire " + weapon);
   switch(weapon)
   {
      case "bullet":
         fireBullet(owner);
         break;
      case "laser":
         fireLaser(owner);
         break;
      case "frag":
         fireFrag(owner);
         break;
      case "gatling":
         fireGatling(owner);
         break;
      case "deathRay":
         fireDeathRay(owner);
         break;
      case "homing":
         fireHoming(owner);
         break;
      case "mine":
         layMine(owner);
         break;
      case "remote":
         fireRemote(owner);
         break;
      case "electric":
         fireElectric(owner);
      default:
         return;
   }
}
function fireBullet(owner)
{
   owner.turret.play();
   if(_root.soundOn)
   {
      _root.soundBullet.start();
   }
   bulletDepth = _root.game.getNextHighestDepth();
   bulletName = "bullet" + bulletDepth;
   bullet = _root.game.attachMovie("bullet",bulletName,bulletDepth);
   owner.swapDepths(bullet);
   bullet.x = owner._x + Math.cos((owner._rotation - 90) * 3.141593 / 180) * SCALE * 4.5 / 16;
   bullet.y = owner._y + Math.sin((owner._rotation - 90) * 3.141593 / 180) * SCALE * 4.5 / 16;
   bullet._x = bullet.x;
   bullet._y = bullet.y;
   bullet._xscale = 100 * (_root.SCALE / 50);
   bullet._yscale = 100 * (_root.SCALE / 50);
   bullet.xSpeed = Math.cos((owner._rotation - 90) * 3.141593 / 180) * BULLETSPEED / BULLETHITCHECKINTERVALS * (_root.SCALE / 50);
   bullet.ySpeed = Math.sin((owner._rotation - 90) * 3.141593 / 180) * BULLETSPEED / BULLETHITCHECKINTERVALS * (_root.SCALE / 50);
   bullet.lifetime = BULLETLIFETIME;
   bullet.deadly = BULLETDEADLY;
   bullet.owner = owner;
   bullet.id = owner.username + "." + owner.nextBulletId;
   owner.nextBulletId = owner.nextBulletId + 1;
   owner.bulletsFired = owner.bulletsFired + 1;
}
function fireLaser(owner)
{
   if(_root.soundOn)
   {
      _root.soundLaser.start();
   }
   laserDepth = _root.game.getNextHighestDepth();
   laserName = "laser" + laserDepth;
   laser = _root.game.attachMovie("laser",laserName,laserDepth);
   owner.swapDepths(laser);
   laser._x = owner._x + Math.cos((owner._rotation - 90) * 3.141593 / 180) * SCALE * 4.5 / 16;
   laser._y = owner._y + Math.sin((owner._rotation - 90) * 3.141593 / 180) * SCALE * 4.5 / 16;
   laser.x = 0;
   laser.y = 0;
   laser.xSpeed = Math.cos((owner._rotation - 90) * 3.141593 / 180) * LASERSPEED / LASERHITCHECKINTERVALS * (_root.SCALE / 50);
   laser.ySpeed = Math.sin((owner._rotation - 90) * 3.141593 / 180) * LASERSPEED / LASERHITCHECKINTERVALS * (_root.SCALE / 50);
   laser.lifetime = LASERLIFETIME;
   laser.deadly = LASERDEADLY;
   laser.active = true;
   laser.owner = owner;
   laser.id = owner.username;
   laser.laserColor = owner.turretColor;
   laser.moveTo(0,0);
   owner.laserReady = false;
   setEquipment(owner,"none");
}
function addAimer(owner)
{
   aimerDepth = _root.game.getNextHighestDepth();
   aimerName = "aimer" + aimerDepth;
   aimer = _root.game.attachMovie("aimer",aimerName,aimerDepth);
   owner.swapDepths(aimer);
   aimer.owner = owner;
   aimer.aimerColor = owner.turretColor;
   return aimer;
}
stop();
var HOST = _root.SELECTEDHOST;
var PORT = 12321;
var MYID = _root.loginInfo.p1n;
var NUMBEROFGAMES;
var GAMEPREVIEWWIDTH = 170;
var GAMEPREVIEWHEIGHT = 60;
var NUMBEROFSCOREBOARDS;
var SCOREBOARDWIDTH = 150;
var LATESTGAMELIST;
var TIMEBETWEENGAMELISTREQUESTS = 125;
var AUTHENTICATED = false;
var PLAYERS = new Object();
var TANKS;
var CURRENTACTIVEPLAYERS;
var MYTANK;
var MASTER = false;
var MODE = "Death Match";
var STATE = 0;
var UNANSWEREDREQUESTS = new Object();
MOVIEWIDTH = 692;
MOVIEHEIGHT = 480;
HEIGHTTOBOTTOM = 80;
STARTWEAPON = "bullet";
BULLETSPEED = 4.5;
BULLETLIFETIME = 250;
LASERSPEED = 70;
LASERLIFETIME = 8;
AIMERLENGTH = 200;
if(DEBUG)
{
   CRATESPAWNTIMEBASE = 0;
   CRATESPAWNTIMERANDOM = 0;
   CRATESPAWNMAZESIZESCALE = 2000;
}
else
{
   CRATESPAWNTIMEBASE = 350;
   CRATESPAWNTIMERANDOM = 200;
   CRATESPAWNMAZESIZESCALE = 2000;
}
BULLETHITCHECKINTERVALS = 7;
LASERHITCHECKINTERVALS = 70;
AIMERHITCHECKINTERVALS = 100;
BULLETDEADLY = 0;
LASERDEADLY = 7;
AIMERACTIVE = 7;
NUMBEROFFRAGMENTS = 8;
NUMBEROFSMOKECLOUDS = 10;
NUMBEROFPUFFCLOUDS = 0;
NUMBEROFDUSTCLOUDS = 20;
NUMBEROFFRAMESBEFOREEND = 125;
NUMBEROFFRAMESFROZEN = 50;
NUMBEROFFRAMESBEFORERESET = 5;
MAXSHAKE = 8;
gameListRequestCount = TIMEBETWEENGAMELISTREQUESTS;
endCount = -1;
resetCount = -1;
shake = 0;
gameX = gameY = 0;
crateTimer = (CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM)) * _root.settingsCrateSpawnModifier;
settingsActiveWeapons = new Array("laser");
var oldTurnLeft = false;
var oldTurnRight = false;
var oldForward = false;
var oldBackup = false;
var oldFire = false;
var updateCount = 0;
var oldBulletSpeeds = new Object();
var unsynchedSlaveBullets = new Array();
onEnterFrame = function()
{
   if(STATE == 3)
   {
      gameListRequestCount--;
      if(gameListRequestCount == 0)
      {
         gameListRequestCount = TIMEBETWEENGAMELISTREQUESTS;
         requestGames();
      }
   }
   var _loc20_;
   var _loc4_;
   var _loc8_;
   var _loc9_;
   var _loc21_;
   var _loc18_;
   var _loc23_;
   var _loc7_;
   var _loc10_;
   var _loc19_;
   var _loc3_;
   var _loc5_;
   var _loc6_;
   var _loc2_;
   if(STATE == 9)
   {
      if(_root.MASTER)
      {
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            turnLeft = MYTANK.turnLeft;
         }
         else
         {
            turnLeft = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            forward = MYTANK.forward;
         }
         else
         {
            forward = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            turnRight = MYTANK.turnRight;
         }
         else
         {
            turnRight = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            backup = MYTANK.backup;
         }
         else
         {
            backup = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            fire = MYTANK.fire;
         }
         else
         {
            fire = false;
         }
         if(turnLeft || forward || turnRight || backup)
         {
            updateCount++;
         }
         PLAYERS[_root.MYID].turnLeft = turnLeft;
         PLAYERS[_root.MYID].forward = forward;
         PLAYERS[_root.MYID].turnRight = turnRight;
         PLAYERS[_root.MYID].backup = backup;
         PLAYERS[_root.MYID].fire = fire;
         if(oldTurnLeft != turnLeft || oldTurnRight != turnRight || oldForward != forward || oldBackup != backup || oldFire != fire || updateCount >= 10)
         {
            updateCount = 0;
            sendPlayerUpdateToSlaves();
         }
         oldTurnLeft = turnLeft;
         oldTurnRight = turnRight;
         oldForward = forward;
         oldBackup = backup;
         oldFire = fire;
         _loc20_ = new Array();
         for(var _loc15_ in _root.game)
         {
            if(_loc15_.indexOf("bullet") == 0)
            {
               _loc4_ = _root.game[_loc15_];
               _loc8_ = oldBulletSpeeds[_loc15_];
               if(_loc8_.x != _loc4_.xSpeed || _loc8_.y != _loc4_.ySpeed)
               {
                  _loc20_.push({x:_loc4_.x,y:_loc4_.y,xSpeed:_loc4_.xSpeed,ySpeed:_loc4_.ySpeed,id:_loc4_.id,lifetime:_loc4_.lifetime});
                  oldBulletSpeeds[_loc15_] = {x:_loc4_.xSpeed,y:_loc4_.ySpeed};
               }
            }
         }
         if(_loc20_.length > 0)
         {
            sendBulletUpdateToSlaves(_loc20_);
         }
         aliveCount = 0;
         for(var _loc22_ in PLAYERS)
         {
            if(PLAYERS[_loc22_].tank.alive)
            {
               aliveCount++;
            }
         }
         if(aliveCount <= 1)
         {
            if(endCount >= 0)
            {
               endCount--;
            }
            if(endCount == NUMBEROFFRAMESFROZEN)
            {
               _root.game.tank0.turret.stop();
               _root.game.tank1.turret.stop();
               _root.game.tank2.turret.stop();
               _loc9_ = 0;
               _loc21_ = 0;
               _loc18_ = "";
               for(_loc22_ in PLAYERS)
               {
                  if(!PLAYERS[_loc22_].tank.alive)
                  {
                     _loc9_ += Math.max(1,PLAYERS[_loc22_].e);
                  }
                  else
                  {
                     _loc18_ = _loc22_;
                     _loc21_ = Math.max(1,PLAYERS[_loc22_].e);
                  }
               }
               _loc23_ = Math.round(Math.min(20,Math.max(1,10 + (_loc9_ - _loc21_) / 100)));
               PLAYERS[_loc22_].e = Number(PLAYERS[_loc22_].e) + _loc23_;
               sendRoundEndedToSlaves(_loc18_);
               sendRoundEndedToServer(_loc18_,_loc23_);
               if(_root.leaveGameRequested)
               {
                  _root.leaveGameRequested = false;
                  sendLeaveGameToServer();
               }
            }
            if(endCount == 0)
            {
               sendCleanUpRoundToSlaves();
               resetCount = NUMBEROFFRAMESBEFORERESET;
            }
         }
         if(!frozen)
         {
            crateTimer--;
         }
         if(!frozen && crateTimer <= 0)
         {
            crateTimer = (CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM) + CRATESPAWNMAZESIZESCALE / _root.reachable.length) * _root.settingsCrateSpawnModifier;
            pos = 0;
            _loc7_ = true;
            _loc10_ = -1;
            _loc19_ = false;
            if(_root.numberOfCrates >= _root.settingsMaxCrates)
            {
               _loc19_ = true;
            }
            while((_root.reachable[pos].used || _loc7_) && _loc10_ < 5 && !_loc19_)
            {
               pos = random(_root.reachable.length);
               _loc7_ = false;
               _loc10_ = _loc10_ + 1;
               _loc3_ = 0;
               while(_loc3_ < _root.TANKS)
               {
                  _loc5_ = Math.floor(_root.game["tank" + _loc3_].x / SCALE);
                  _loc6_ = Math.floor(_root.game["tank" + _loc3_].y / SCALE);
                  if(Math.abs(_root.reachable[pos].x - _loc5_) + Math.abs(_root.reachable[pos].y - _loc6_) <= 1 && _root.game["tank" + _loc3_].alive)
                  {
                     _loc7_ = true;
                  }
                  _loc3_ = _loc3_ + 1;
               }
            }
            rot = Math.random() * 90 - 45;
            weapon = random(_root.settingsActiveWeapons.length);
            if(_loc10_ < 5 && !_loc19_)
            {
               _root.spawnCrate(pos,rot,weapon);
               sendCrateSpawnToSlaves(pos,rot,weapon);
            }
         }
      }
      else
      {
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            turnLeft = MYTANK.turnLeft;
         }
         else
         {
            turnLeft = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            forward = MYTANK.forward;
         }
         else
         {
            forward = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            turnRight = MYTANK.turnRight;
         }
         else
         {
            turnRight = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            backup = MYTANK.backup;
         }
         else
         {
            backup = false;
         }
         if(MYTANK.alive && !_root.frozen && !_root.chatPanel.active)
         {
            fire = MYTANK.fire;
         }
         else
         {
            fire = false;
         }
         if(turnLeft || forward || turnRight || backup)
         {
            updateCount++;
         }
         PLAYERS[_root.MYID].turnLeft = turnLeft;
         PLAYERS[_root.MYID].forward = forward;
         PLAYERS[_root.MYID].turnRight = turnRight;
         PLAYERS[_root.MYID].backup = backup;
         PLAYERS[_root.MYID].fire = fire;
         if(oldTurnLeft != turnLeft || oldTurnRight != turnRight || oldForward != forward || oldBackup != backup || oldFire != fire || updateCount >= 10)
         {
            updateCount = 0;
            sendPlayerUpdateToMaster();
         }
         oldTurnLeft = turnLeft;
         oldTurnRight = turnRight;
         oldForward = forward;
         oldBackup = backup;
         oldFire = fire;
         _loc3_ = 0;
         while(_loc3_ < unsynchedSlaveBullets.length)
         {
            for(_loc15_ in _root.game)
            {
               if(_loc15_.indexOf("bullet") == 0)
               {
                  _loc2_ = _root.game[_loc15_];
                  if(_loc2_.id == unsynchedSlaveBullets[_loc3_].id)
                  {
                     _loc2_.x = unsynchedSlaveBullets[_loc3_].x;
                     _loc2_.y = unsynchedSlaveBullets[_loc3_].y;
                     _loc2_.xSpeed = unsynchedSlaveBullets[_loc3_].xSpeed;
                     _loc2_.ySpeed = unsynchedSlaveBullets[_loc3_].ySpeed;
                     _loc2_.x += _loc2_.xSpeed * _root.BULLETHITCHECKINTERVALS;
                     _loc2_.y += _loc2_.ySpeed * _root.BULLETHITCHECKINTERVALS;
                     _loc2_.lifetime = unsynchedSlaveBullets[_loc3_].lifetime;
                     unsynchedSlaveBullets.splice(_loc3_,1);
                     _loc3_ = _loc3_ - 1;
                     break;
                  }
               }
            }
            _loc3_ = _loc3_ + 1;
         }
      }
   }
   else if(STATE == 7)
   {
      if(_root.MASTER)
      {
         if(resetCount >= 0)
         {
            resetCount--;
         }
         if(resetCount == 0)
         {
            endCount = NUMBEROFFRAMESBEFOREEND + NUMBEROFFRAMESFROZEN;
            generateMasterMazeAndStartCountdown();
         }
      }
   }
   else if(STATE == 6)
   {
      if(_root.leaveGameRequested)
      {
         _root.leaveGameRequested = false;
         sendLeaveGameToServer();
      }
   }
};
_root.leaveGame._visible = false;
_root.leaveGameRequested = false;
var connection = new XMLSocket();
connection.onConnect = function(success)
{
   if(success)
   {
      STATE = 1;
      requestAuthenticatedPlayerInfo();
   }
   else
   {
      displayErrorMessage("Couldn\'t connect to game server. Please wait a while and try again");
   }
};
connection.onClose = function()
{
   trace("Connection lost");
   _root.MASTER = false;
   _root.leaveGameRequested = false;
   _root.leaveGame._visible = false;
   cleanUpRound();
   removeScoreboards();
   clearGameState();
   removeGamePanels();
   removeVariousUI();
   removeChatPanel();
   removeContactingServerIcon();
   removeWaitingIcon();
   displayErrorMessage("Lost connection to server");
   STATE = 0;
};
connection.onXML = function(doc)
{
   if(VERBOSE)
   {
      trace("Received XML: " + doc);
   }
   var _loc11_;
   var _loc10_;
   var _loc3_;
   var _loc9_;
   var _loc7_;
   var _loc5_;
   var _loc6_;
   var _loc8_;
   var _loc4_;
   var _loc0_;
   switch(doc.firstChild.attributes.type)
   {
      case "result":
         if(UNANSWEREDREQUESTS[doc.firstChild.attributes.id] != undefined)
         {
            _loc11_ = UNANSWEREDREQUESTS[doc.firstChild.attributes.id];
            UNANSWEREDREQUESTS[doc.firstChild.attributes.id] = undefined;
            switch(_loc11_)
            {
               case "authenticate":
                  removeContactingServerIcon();
                  if(STATE == 1)
                  {
                     if(doc.firstChild.childNodes[1].firstChild.nodeValue == "true")
                     {
                        _root.AUTHENTICATED = true;
                        insertChatPanel();
                        _root.chatMessagesPanel.insertMessage("Welcome to the TankTrouble chat!","info","System");
                        _root.chatMessagesPanel.insertMessage("Activate the chat by pressing Enter. Type /h for further help","info","System");
                        STATE = 2;
                        requestGames();
                     }
                     else
                     {
                        displayErrorMessage("Couldn\'t authenticate with the game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue);
                     }
                  }
                  else if(VERBOSE)
                  {
                     trace("RECEIVED WRONG authenticate MESSAGE: " + STATE);
                  }
                  break;
               case "listgames":
                  if(doc.firstChild.childNodes[1].firstChild.nodeValue == "true")
                  {
                     if(STATE <= 3)
                     {
                        _loc10_ = doc.firstChild.childNodes[2].childNodes[1].firstChild.nodeValue == "true";
                        updateGamePanels(doc.firstChild.childNodes[2].childNodes[3],_loc10_);
                        if(_loc10_)
                        {
                           if(!_root.randomGamePanel)
                           {
                              insertRandomGamePanel();
                           }
                        }
                        else
                        {
                           removeRandomGamePanel();
                        }
                        _root.CURRENTGAMESONSERVER = parseInt(doc.firstChild.childNodes[2].childNodes[0].firstChild.nodeValue);
                        _root.MAXGAMESONSERVER = parseInt(doc.firstChild.childNodes[2].childNodes[2].firstChild.nodeValue);
                        if(!_root.newGamePanel && _root.CURRENTGAMESONSERVER < _root.MAXGAMESONSERVER)
                        {
                           insertCreateGamePanel();
                        }
                        else if(_root.CURRENTGAMESONSERVER >= _root.MAXGAMESONSERVER)
                        {
                           removeCreateGamePanel();
                        }
                        if(!_root.flagAndTextPanel)
                        {
                           insertVariousUI();
                        }
                        else
                        {
                           _root.flagAndTextPanel.message.text = "You are connected to " + _root.SELECTEDCOUNTRY + " (" + _root.CURRENTGAMESONSERVER + " game" + (_root.CURRENTGAMESONSERVER != 1 ? "s" : "") + ")";
                        }
                     }
                     if(STATE == 2)
                     {
                        STATE = 3;
                     }
                  }
                  else
                  {
                     displayErrorMessage("Couldn\'t retrieve game list from game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue);
                  }
                  break;
               case "joingame":
               case "joinrandomgame":
                  if(doc.firstChild.childNodes[1].firstChild.nodeValue == "true")
                  {
                     _root.leaveGame.update();
                     _root.leaveGame._visible = true;
                  }
                  else
                  {
                     displayErrorMessage("Couldn\'t join game on game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue);
                     removeWaitingIcon();
                     STATE = 2;
                     requestGames();
                  }
                  break;
               case "creategame":
                  if(doc.firstChild.childNodes[1].firstChild.nodeValue == "true")
                  {
                     _root.leaveGame.update();
                     _root.leaveGame._visible = true;
                  }
                  else
                  {
                     displayErrorMessage("Couldn\'t create and join game on game server: " + doc.firstChild.childNodes[0].firstChild.nodeValue);
                     removeWaitingIcon();
                     STATE = 2;
                     requestGames();
                  }
                  break;
               case "leavegame":
                  if(doc.firstChild.childNodes[1].firstChild.nodeValue == "true")
                  {
                     _root.chatMessagesPanel.insertMessage("You left the game: " + doc.firstChild.firstChild.firstChild.nodeValue,"info","System");
                     _root.MASTER = false;
                     _root.leaveGameRequested = false;
                     _root.leaveGame._visible = false;
                     cleanUpRound();
                     removeScoreboards();
                     clearGameState();
                     removeWaitingIcon();
                     STATE = 2;
                     requestGames();
                  }
                  else
                  {
                     displayErrorMessage("Couldn\'t leave game: " + doc.firstChild.childNodes[0].firstChild.nodeValue);
                  }
            }
         }
         else if(VERBOSE)
         {
            trace("RECEIVED RESPONSE WHICH DID NOT MATCH A REQUEST: " + doc.firstChild.attributes.id);
         }
         return;
      case "playerjoinedgame":
         if(STATE >= 6)
         {
            _root.chatMessagesPanel.insertMessage(doc.firstChild.firstChild.firstChild.nodeValue + " joined the game","info","System");
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG playerjoinedgame MESSAGE: " + STATE);
         }
         return;
      case "playerleftgame":
         if(STATE >= 6)
         {
            _root.chatMessagesPanel.insertMessage(doc.firstChild.firstChild.firstChild.nodeValue + " left the game","info","System");
            _loc3_ = 0;
            while(_loc3_ < _root.TANKS)
            {
               if(_root.game["tank" + _loc3_].username == doc.firstChild.firstChild.firstChild.nodeValue)
               {
                  if(_root.game["tank" + _loc3_].alive)
                  {
                     _root.chatMessagesPanel.insertMessage("Let him burn!","info","System");
                     destroyTank(_loc3_);
                  }
               }
               _loc3_ = _loc3_ + 1;
            }
            delete PLAYERS[doc.firstChild.firstChild.firstChild.nodeValue];
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG playerleftgame MESSAGE: " + STATE);
         }
         return;
      case "masterelected":
         if(STATE == 6)
         {
            if(doc.firstChild.firstChild.firstChild.nodeValue == _root.loginInfo.p1n)
            {
               _root.MASTER = true;
               if(DEBUG)
               {
                  _loc9_ = _root.createTextField("debugMessage",_root.getNextHighestDepth(),0,0,400,200);
                  _loc7_ = new TextFormat();
                  _loc7_.color = 16711680;
                  _loc7_.size = 18;
                  _loc7_.font = "Arial";
                  _loc9_.setNewTextFormat(_loc7_);
                  _loc9_.text = "M";
               }
            }
            else if(VERBOSE)
            {
               trace("RECEIVED WRONG masterelected player id: " + doc.firstChild.firstChild.firstChild.nodeValue);
            }
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG masterelected MESSAGE: " + STATE);
         }
         return;
      case "gamestate":
         if(STATE >= 6)
         {
            setupGameState(doc);
            if(STATE == 6 && _root.MASTER)
            {
               generateMasterMazeAndStartCountdown();
            }
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG gamestate MESSAGE: " + STATE);
         }
         return;
      case "updateslaves":
         removeWaitingIcon();
         _loc5_ = doc.firstChild.firstChild.firstChild.nodeValue;
         _loc6_ = _loc5_.indexOf(":");
         _loc8_ = _loc5_.substr(0,_loc6_);
         _loc4_ = new XML(Base64.Decode(_loc5_.substr(_loc6_ + 1)));
         switch(_loc8_)
         {
            case "maze":
               if((STATE == 6 || STATE == 7) && !_root.MASTER)
               {
                  setupSlaveMaze(_loc4_.firstChild);
                  _root.frozen = true;
                  STATE = 8;
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG maze MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "countdown":
               if(STATE == 8)
               {
                  insertCountdownPanel(_loc4_.firstChild.firstChild.nodeValue);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG countdown MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "roundstarted":
               if(STATE == 8)
               {
                  insertCountdownPanel("GO!");
                  _root.frozen = false;
                  if(_root.MASTER)
                  {
                     sendRoundStartedToServer();
                  }
                  STATE = 9;
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG roundstarted MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "roundended":
               if(STATE == 9)
               {
                  _root.frozen = true;
                  if(_root.leaveGameRequested)
                  {
                     _root.leaveGameRequested = false;
                     sendLeaveGameToServer();
                  }
                  else
                  {
                     PLAYERS[_loc4_.firstChild.firstChild.nodeValue].scoreboardPanel.scoreboard.add(1);
                  }
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG roundended MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "cleanup":
               if(STATE == 9)
               {
                  cleanUpRound();
                  STATE = 7;
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG cleanup MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "playerupdate":
               if(STATE == 9 && !_root.MASTER)
               {
                  updateSlavePlayer(_loc4_);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG playerupdate MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "bulletupdate":
               if(STATE == 9 && !_root.MASTER)
               {
                  updateSlaveBullets(_loc4_);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG bulletupdate MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "crate":
               if(STATE == 9 && !_root.MASTER)
               {
                  spawnSlaveCrate(_loc4_);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG crate MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "weapon":
               if(STATE == 9 && !_root.MASTER)
               {
                  setSlaveWeapon(_loc4_);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG weapon MESSAGE: " + STATE + " " + doc);
               }
               break;
            case "kill":
               if(STATE == 9 && !_root.MASTER)
               {
                  killPlayer(_loc4_);
               }
               else if(VERBOSE)
               {
                  trace("RECEIVED WRONG kill MESSAGE: " + STATE + " " + doc);
               }
               break;
            default:
               if(VERBOSE)
               {
                  trace("RECEIVED WRONG updateslaves MESSAGE: " + doc);
               }
         }
         return;
      case "updatemaster":
         _loc5_ = doc.firstChild.firstChild.firstChild.nodeValue;
         _loc6_ = _loc5_.indexOf(":");
         _loc8_ = _loc5_.substr(0,_loc6_);
         _loc4_ = new XML(Base64.Decode(_loc5_.substr(_loc6_ + 1)));
         if((_loc0_ = _loc8_) !== "playerupdate")
         {
            if(VERBOSE)
            {
               trace("RECEIVED WRONG updatemaster MESSAGE: " + doc);
            }
         }
         else if(STATE == 9 && _root.MASTER)
         {
            updateMasterPlayer(_loc4_);
            sendPlayerUpdateToSlaves();
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG playerupdate MESSAGE: " + STATE + " " + doc);
         }
         return;
      case "ping":
         if(STATE >= 2)
         {
            sendPingResultToServer(doc.firstChild.attributes.id);
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG ping MESSAGE: " + STATE + " " + doc);
         }
         return;
      case "gameended":
         if(STATE >= 4)
         {
            _root.chatMessagesPanel.insertMessage("The game ended: " + doc.firstChild.firstChild.firstChild.nodeValue,"info","System");
            _root.MASTER = false;
            _root.leaveGameRequested = false;
            _root.leaveGame._visible = false;
            cleanUpRound();
            removeScoreboards();
            clearGameState();
            removeWaitingIcon();
            STATE = 2;
            requestGames();
         }
         else if(VERBOSE)
         {
            trace("RECEIVED WRONG gameended MESSAGE: " + STATE + " " + doc);
         }
         return;
      case "chat":
         _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue,"chat",doc.firstChild.childNodes[1].firstChild.nodeValue);
         return;
      case "gamechat":
         _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue,"gamechat",doc.firstChild.childNodes[1].firstChild.nodeValue);
         return;
      case "playerchat":
         _root.chatMessagesPanel.insertMessage(doc.firstChild.childNodes[0].firstChild.nodeValue,"privatechat",doc.firstChild.childNodes[1].firstChild.nodeValue);
         _root.PREVIOUS_PRIVATE_SENDER = doc.firstChild.childNodes[1].firstChild.nodeValue;
         return;
      case "error":
         displayErrorMessage(doc.firstChild.firstChild.nodeValue);
         return;
      default:
         if(VERBOSE)
         {
            trace("UNKNOWN MESSAGE RECEIVED: " + STATE);
            return;
         }
         return;
   }
};
if(!connection.connect(HOST,PORT))
{
   displayErrorMessage("Couldn\'t connect to game server. Please wait a while and try again.");
}
