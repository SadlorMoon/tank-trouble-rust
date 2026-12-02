function shuffleMessage(m)
{
   var _loc1_ = m.split("&");
   var _loc2_ = 0;
   var _loc3_;
   var _loc4_;
   while(_loc2_ < _loc1_.length)
   {
      _loc3_ = Math.floor(Math.random() * _loc1_.length);
      _loc4_ = _loc1_[_loc2_];
      _loc1_[_loc2_] = _loc1_[_loc3_];
      _loc1_[_loc3_] = _loc4_;
      _loc2_ = _loc2_ + 1;
   }
   return _loc1_.join("&");
}
function decodeMessage(m)
{
   var _loc4_ = {};
   var _loc3_ = Base64.Decode(m).split("&");
   var _loc1_ = 0;
   var _loc2_;
   while(_loc1_ < _loc3_.length)
   {
      _loc2_ = _loc3_[_loc1_].split("=");
      _loc4_[_loc2_[0]] = _loc2_[1];
      _loc1_ = _loc1_ + 1;
   }
   return _loc4_;
}
function squaredDistanceToLine(a, b, p)
{
   var _loc3_ = {x:p.x - a.x,y:p.y - a.y};
   var _loc2_ = {x:b.x - a.x,y:b.y - a.y};
   var _loc8_ = _loc2_.x * _loc2_.x + _loc2_.y * _loc2_.y;
   var _loc6_ = (_loc3_.x * _loc2_.x + _loc3_.y * _loc2_.y) / _loc8_;
   if(_loc6_ < 0)
   {
      return _loc3_.x * _loc3_.x + _loc3_.y * _loc3_.y;
   }
   if(_loc6_ > 1)
   {
      return (b.x - p.x) * (b.x - p.x) + (b.y - p.y) * (b.y - p.y);
   }
   var _loc7_ = {x:a.x + _loc2_.x * _loc6_,y:a.y + _loc2_.y * _loc6_};
   return (_loc7_.x - p.x) * (_loc7_.x - p.x) + (_loc7_.y - p.y) * (_loc7_.y - p.y);
}
function visitSite()
{
}
function setMousePos(ex, ey)
{
   _root.xMouse = ex;
   _root.yMouse = ey;
}
function uploadGameStatistics(theLink)
{
   if(_root.unsentScraps == undefined || _root.unsentScraps == 0)
   {
      if(theLink != undefined && theLink != "")
      {
         urlString = "javascript: window.open(\"" + theLink + "\", \"_self\");";
         if(!DEBUG && !OTHER_HOST)
         {
         }
      }
      return undefined;
   }
   var _loc16_ = "http://www.pixvi.net/includes/updateGameStatistics.php?q=";
   var _loc6_ = "";
   if(_root.loginInfo.rankedMatch)
   {
      _loc6_ += "ranked";
   }
   _loc6_ += "&players=" + (!_root.AIEnabled ? _root.TANKS : 1);
   _loc6_ += "&rounds=" + _root.unsentRoundsCompleted;
   _loc6_ += "&tanksScrapped=" + _root.unsentScraps;
   var _loc5_;
   var _loc3_;
   var _loc7_;
   var _loc4_;
   var _loc9_;
   var _loc10_;
   var _loc8_;
   if(_root.loginInfo.rankedMatch)
   {
      _loc5_ = new Array();
      _loc3_ = 0;
      while(_loc3_ < _root.unsentKills.length)
      {
         if(_loc5_[_root.unsentKills[_loc3_][0]] == undefined)
         {
            _loc5_[_root.unsentKills[_loc3_][0]] = {kills:0,suicides:0,deaths:0,victories:0,experience:0};
         }
         if(_loc5_[_root.unsentKills[_loc3_][1]] == undefined)
         {
            _loc5_[_root.unsentKills[_loc3_][1]] = {kills:0,suicides:0,deaths:0,victories:0,experience:0};
         }
         if(_root.unsentKills[_loc3_][0] == _root.unsentKills[_loc3_][1])
         {
            _loc5_[_root.unsentKills[_loc3_][0]].suicides++;
         }
         else
         {
            _loc5_[_root.unsentKills[_loc3_][0]].kills++;
         }
         _loc5_[_root.unsentKills[_loc3_][1]].deaths++;
         _loc3_ = _loc3_ + 1;
      }
      _loc3_ = 0;
      while(_loc3_ < _root.unsentVictories.length)
      {
         if(_loc5_[_root.unsentVictories[_loc3_][0]] == undefined)
         {
            _loc5_[_root.unsentVictories[_loc3_][0]] = {kills:0,suicides:0,deaths:0,victories:0,experience:0};
         }
         _loc5_[_root.unsentVictories[_loc3_][0]].victories++;
         _loc5_[_root.unsentVictories[_loc3_][0]].experience += _root.unsentVictories[_loc3_][1];
         _loc3_ = _loc3_ + 1;
      }
      _loc7_ = new Array();
      _loc3_ = 0;
      while(_loc3_ < _root.unsentKills.length)
      {
         if(_loc7_[_root.unsentKills[_loc3_][0] + "," + _root.unsentKills[_loc3_][1]] == undefined)
         {
            _loc7_[_root.unsentKills[_loc3_][0] + "," + _root.unsentKills[_loc3_][1]] = 0;
         }
         _loc7_[_root.unsentKills[_loc3_][0] + "," + _root.unsentKills[_loc3_][1]]++;
         _loc3_ = _loc3_ + 1;
      }
      _loc3_ = 0;
      for(key in _loc5_)
      {
         _loc4_ = _loc5_[key];
         _loc6_ += "&p" + _loc3_ + "=" + key + "&k" + _loc3_ + "=" + _loc4_.kills + "&s" + _loc3_ + "=" + _loc4_.suicides + "&d" + _loc3_ + "=" + _loc4_.deaths + "&v" + _loc3_ + "=" + _loc4_.victories + "&e" + _loc3_ + "=" + _loc4_.experience;
         _loc3_ = _loc3_ + 1;
      }
      _loc3_ = 0;
      for(key in _loc7_)
      {
         _loc9_ = _loc7_[key];
         _loc10_ = key.split(",")[0];
         _loc8_ = key.split(",")[1];
         _loc6_ += "&killer" + _loc3_ + "=" + _loc10_ + "&victim" + _loc3_ + "=" + _loc8_ + "&kills" + _loc3_ + "=" + _loc9_;
         _loc3_ = _loc3_ + 1;
      }
   }
   _loc16_ += Base64.Encode(shuffleMessage(_loc6_));
   var _loc17_ = _root.createEmptyMovieClip("serverInfo" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc17_.loadVariables(_loc16_,"POST");
   _loc17_.onEnterFrame = function()
   {
      if(this.response != undefined)
      {
         this.removeMovieClip();
      }
      else if(this._alpha < 100)
      {
         this._alpha += 10;
      }
      var _loc3_;
      if(this.r != undefined)
      {
         this.response = _root.decodeMessage(this.r);
         if(this.response.error == undefined)
         {
            _root.scrapyard = this.response.scrapyard;
            urlString = "";
            _loc3_ = 0;
            while(_loc3_ < _root.TANKS)
            {
               if(_root.loginInfo.actualRankedPlayers[_loc3_])
               {
                  urlString += "javascript: setScore(\'" + _root.loginInfo["p" + (_loc3_ + 1) + "n"].toLowerCase() + "-weeklyScore\', \'(" + this.response[_root.loginInfo["p" + (_loc3_ + 1) + "n"].toLowerCase() + "-wv"] + ")\');";
               }
               _loc3_ = _loc3_ + 1;
            }
            urlString += "javascript: setDataUploaded(true);";
            if(theLink != undefined && theLink != "")
            {
               urlString += "javascript: window.open(\"" + theLink + "\", \"_self\");";
            }
            if(!DEBUG && !OTHER_HOST)
            {
            }
         }
         else
         {
            displayErrorSign();
         }
         this.r = undefined;
      }
   };
}
function unlockAchievement(achievementId, user, key)
{
   var _loc4_ = "includes/achievement.php?q=";
   var _loc3_ = "";
   _loc3_ += "id=" + achievementId;
   _loc3_ += "&user=" + user;
   _loc3_ += "&k=" + key;
   _loc4_ += Base64.Encode(shuffleMessage(_loc3_));
   var _loc5_ = _root.createEmptyMovieClip("serverInfo" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc5_.loadVariables("http://www.pixvi.net/" + _loc4_,"POST");
   _loc5_.onEnterFrame = function()
   {
      if(this.response != undefined)
      {
         this.removeMovieClip();
      }
      else if(this._alpha < 100)
      {
         this._alpha += 10;
      }
      if(this.r != undefined)
      {
         this.response = _root.decodeMessage(this.r);
         if(this.response.error == undefined)
         {
            urlString = "";
            urlString += "javascript: achievement_cb(\'" + Base64.Decode(this.response.box) + "\');";
            if(!DEBUG && !OTHER_HOST)
            {
            }
         }
         else
         {
            displayErrorSign();
         }
         this.r = undefined;
      }
   };
}
function achievementProgress(achievementId, progress, user, key)
{
   var _loc4_ = "includes/achievement.php?q=";
   var _loc3_ = "";
   _loc3_ += "id=" + achievementId;
   _loc3_ += "&user=" + user;
   _loc3_ += "&progress=" + progress;
   _loc3_ += "&k=" + key;
   _loc4_ += Base64.Encode(shuffleMessage(_loc3_));
   var _loc5_ = _root.createEmptyMovieClip("serverInfo" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc5_.loadVariables("http://www.pixvi.net/" + _loc4_,"POST");
   _loc5_.onEnterFrame = function()
   {
      if(this.response != undefined)
      {
         this.removeMovieClip();
      }
      else if(this._alpha < 100)
      {
         this._alpha += 10;
      }
      if(this.r != undefined)
      {
         this.response = _root.decodeMessage(this.r);
         if(this.response.error == undefined)
         {
            if(this.response.unlock != undefined)
            {
               urlString = "";
               urlString += "javascript: achievement_cb(\'" + Base64.Decode(this.response.box) + "\');";
               if(!DEBUG && !OTHER_HOST)
               {
               }
            }
         }
         else
         {
            displayErrorSign();
         }
         this.r = undefined;
      }
   };
}
function multipleAchievementProgress(achievementIds, progress, user, key)
{
   trace(achievementIds);
   var _loc4_ = "includes/achievement.php?q=";
   var _loc3_ = "";
   _loc3_ += "id=" + achievementIds;
   _loc3_ += "&multiple=true";
   _loc3_ += "&user=" + user;
   _loc3_ += "&progress=" + progress;
   _loc3_ += "&k=" + key;
   _loc4_ += Base64.Encode(shuffleMessage(_loc3_));
   var _loc5_ = _root.createEmptyMovieClip("serverInfo" + _root.getNextHighestDepth(),_root.getNextHighestDepth());
   _loc5_.loadVariables("http://www.pixvi.net/" + _loc4_,"POST");
   _loc5_.onEnterFrame = function()
   {
      if(this.response != undefined)
      {
         this.removeMovieClip();
      }
      else if(this._alpha < 100)
      {
         this._alpha += 10;
      }
      if(this.r != undefined)
      {
         this.response = _root.decodeMessage(this.r);
         if(this.response.error == undefined)
         {
            if(this.response.unlock != undefined)
            {
               urlString = "";
               urlString += "javascript: achievement_cb(\'" + Base64.Decode(this.response.box) + "\');";
               if(!DEBUG && !OTHER_HOST)
               {
               }
            }
         }
         else
         {
            displayErrorSign();
         }
         this.r = undefined;
      }
   };
}
DEBUG = false;
VERBOSE = false;
if(DEBUG)
{
   var debugMessage = _root.createTextField("debugMessage",_root.getNextHighestDepth(),0,0,400,200);
   var debugTextFormat = new TextFormat();
   debugTextFormat.color = 16711680;
   debugTextFormat.size = 64;
   debugTextFormat.font = "Arial";
   debugMessage.setNewTextFormat(debugTextFormat);
   debugMessage.text = "DEBUG!";
}
OTHER_HOST = false;
stop();
soundBullet = new Sound(this);
soundBullet.attachSound("soundBullet");
soundClick = new Sound(this);
soundClick.attachSound("load");
soundExplosion = new Sound(this);
soundExplosion.attachSound("explosion5");
soundExplosion2 = new Sound(this);
soundExplosion2.attachSound("explosion3");
soundExplosion3 = new Sound(this);
soundExplosion3.attachSound("soundFragBomb");
soundBounce0 = new Sound(this);
soundBounce0.attachSound("pingpong");
soundBounce1 = new Sound(this);
soundBounce1.attachSound("pingpong2");
soundLaser = new Sound(this);
soundLaser.attachSound("soundLaser");
soundCrate = new Sound(this);
soundCrate.attachSound("crateSpawn");
soundCrateLand = new Sound(this);
soundCrateLand.attachSound("soundCrateLand");
soundFragment = new Sound(this);
soundFragment.attachSound("soundFragment");
soundFragmentHit = new Sound(this);
soundFragmentHit.attachSound("soundFragmentHit");
soundFragmentHit2 = new Sound(this);
soundFragmentHit2.attachSound("soundFragmentHit2");
soundPoof = new Sound(this);
soundPoof.attachSound("soundPoof");
soundGatlingMotor = new Sound(this);
soundGatlingMotor.attachSound("soundGatlingMotor");
soundGatlingMotorStart = new Sound(this);
soundGatlingMotorStart.attachSound("soundGatlingMotorStart");
soundGatlingMotorStop = new Sound(this);
soundGatlingMotorStop.attachSound("soundGatlingMotorStop");
soundGatlingShot = new Sound(this);
soundGatlingShot.attachSound("soundGatlingShot");
soundDeathRayCharge = new Sound(this);
soundDeathRayCharge.attachSound("soundDeathRayCharge");
soundDeathRayFire = new Sound(this);
soundDeathRayFire.attachSound("soundDeathRayFire");
soundHoming = new Sound(this);
soundHoming.attachSound("soundHoming");
soundHoming2 = new Sound(this);
soundHoming2.attachSound("soundHoming2");
soundHoming3 = new Sound(this);
soundHoming3.attachSound("soundHomingFire");
soundMineLand = new Sound(this);
soundMineLand.attachSound("soundMineLand");
soundMineActivate = new Sound(this);
soundMineActivate.attachSound("soundMineActivate");
soundMineArm = new Sound(this);
soundMineArm.attachSound("soundMineArm");
soundMineDetonate = new Sound(this);
soundMineDetonate.attachSound("soundMineDetonateCharge");
soundRemoteSignal = new Sound(this);
soundRemoteSignal.attachSound("soundRemoteSignal");
settingsActiveWeapons = new Array("laser","frag","gatling","homing","deathRay","mine","remote");
settingsMaxBullets = 5;
settingsMaxCrates = 3;
settingsCrateSpawnModifier = 1;
settingsPlayRandomMazes = true;
settingsPlayMyCustomMazes = true;
settingsPlayOtherCustomMazes = false;
settingsUseNewMouseControl = false;
settingsUseSmoothCollision = true;
String.prototype.trim = function()
{
   var _loc2_ = 0;
   var _loc3_ = this.length - 1;
   while(this.charAt(_loc2_) == " ")
   {
      _loc2_ = _loc2_ + 1;
   }
   while(this.charAt(_loc3_) == " ")
   {
      _loc3_ = _loc3_ - 1;
   }
   return this.substr(_loc2_,_loc3_ - _loc2_ + 1);
};
_root.loginInfo = decodeMessage(initCode);
if(DEBUG)
{
   _root.loginInfo.alphaTester = 1;
   _root.loginInfo.numUsers = 1;
   randomChoice = Math.random();
   if(randomChoice > 0.66)
   {
      _root.loginInfo.p1n = "bbc" + Math.floor(Math.random() * 100);
   }
   else if(randomChoice > 0.33)
   {
      _root.loginInfo.p1n = "purup" + Math.floor(Math.random() * 100);
   }
   else
   {
      _root.loginInfo.p1n = "boll" + Math.floor(Math.random() * 100);
   }
   _root.loginInfo.p1s = 0;
   _root.loginInfo.p1e = 0;
   _root.loginInfo.p1trac = 2500134;
   _root.loginInfo.p1turc = 6710886;
   _root.loginInfo.p1ta = 0;
   _root.loginInfo.p1bara = 0;
   _root.loginInfo.p1fa = 0;
   _root.loginInfo.p1baca = 0;
   _root.loginInfo.p1bad = 0;
}
var myMazesFetcher = new MazeDataFetcher(new Array(_root.loginInfo.p1n,_root.loginInfo.p2n,_root.loginInfo.p3n));
var otherPeoplesMazesFetcher = new MazeDataFetcher(new Array());
var myMenu = new ContextMenu();
myMenu.hideBuiltInItems();
_root.menu = myMenu;
var bigOlFunc = "function dummyExternalInterfaceFunc() { moveFunc = function(e){var isMSIE = /*@cc_on!@*/false;var offsetX = (window.pageXOffset? window.pageXOffset : (document.body.scrollLeft ? document.body.scrollLeft : document.documentElement.scrollLeft - (isMSIE?2:0)));var offsetY = (window.pageYOffset? window.pageYOffset : (document.body.scrollTop ? document.body.scrollTop : document.documentElement.scrollTop - (isMSIE?2:0)));theTankTroubleGame.setMousePos(e.clientX + offsetX - theTankTroubleGameLeft, e.clientY + offsetY - theTankTroubleGameTop);};" + "resizeFunc = function(){ var curleft = curtop = 0; var obj = theTankTroubleGame; if (obj.offsetParent) { do { curleft += obj.offsetLeft; curtop += obj.offsetTop; } while (obj = obj.offsetParent); } theTankTroubleGameLeft = curleft; theTankTroubleGameTop = curtop; };" + "var theTankTroubleGameLeft = 0; var theTankTroubleGameTop = 0; var stupid = (document.addEventListener == null);" + "var theTankTroubleGame = document.getElementById(\'TankTroubleGame\'); if (theTankTroubleGame == null){ theTankTroubleGame = document.getElementsByName(\'TankTroubleGame\')[0]; }" + "if (!stupid) { document.addEventListener(\'mousemove\', moveFunc, false); window.addEventListener(\'resize\', resizeFunc, false); }else{ document.attachEvent(\'onmousemove\', moveFunc); window.attachEvent(\'onresize\', resizeFunc); } window.onbeforeunload = unloadFunc;" + "resizeFunc(); return \'OK\'; }()";
if(flash.external.ExternalInterface.available && false)
{
   flash.external.ExternalInterface.addCallback("uploadGameStatistics",null,uploadGameStatistics);
   flash.external.ExternalInterface.addCallback("setMousePos",null,setMousePos);
   if(String(flash.external.ExternalInterface.call(bigOlFunc)) == "null")
   {
   }
}
onMouseMove = function()
{
   setMousePos(_root._xmouse,_root._ymouse);
};
