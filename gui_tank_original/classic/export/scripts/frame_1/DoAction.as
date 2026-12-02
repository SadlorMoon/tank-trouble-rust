function squaredDistanceToLine(a, b, p)
{
   var _loc3_ = {x:p.x - a.x,y:p.y - a.y};
   var _loc1_ = {x:b.x - a.x,y:b.y - a.y};
   var _loc8_ = _loc1_.x * _loc1_.x + _loc1_.y * _loc1_.y;
   var _loc5_ = (_loc3_.x * _loc1_.x + _loc3_.y * _loc1_.y) / _loc8_;
   if(_loc5_ < 0)
   {
      return _loc3_.x * _loc3_.x + _loc3_.y * _loc3_.y;
   }
   if(_loc5_ > 1)
   {
      return (b.x - p.x) * (b.x - p.x) + (b.y - p.y) * (b.y - p.y);
   }
   var _loc4_ = {x:a.x + _loc1_.x * _loc5_,y:a.y + _loc1_.y * _loc5_};
   return (_loc4_.x - p.x) * (_loc4_.x - p.x) + (_loc4_.y - p.y) * (_loc4_.y - p.y);
}
function visitSite()
{
   getURL("https://www.purup.com", "_blank");
}
function setMousePos(ex, ey)
{
   _root.xMouse = ex;
   _root.yMouse = ey;
}
stop();
_root.loginInfo = {};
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
var myMenu = new ContextMenu();
myMenu.hideBuiltInItems();
var copyrightText = new ContextMenuItem("© 2007 www.purup.com",visitSite);
myMenu.customItems.push(copyrightText);
_root.menu = myMenu;
var bigOlFunc = "function dummyExternalInterfaceFunc() { moveFunc = function(e){var isMSIE = /*@cc_on!@*/false;var offsetX = (window.pageXOffset? window.pageXOffset : (document.body.scrollLeft ? document.body.scrollLeft : document.documentElement.scrollLeft - (isMSIE?2:0)));var offsetY = (window.pageYOffset? window.pageYOffset : (document.body.scrollTop ? document.body.scrollTop : document.documentElement.scrollTop - (isMSIE?2:0)));var scale = 712 / theTankTroubleGame.offsetWidth;theTankTroubleGame.setMousePos((e.clientX + offsetX - theTankTroubleGameLeft)*scale, (e.clientY + offsetY - theTankTroubleGameTop)*scale);};" + "resizeFunc = function(){ var curleft = curtop = 0; var obj = theTankTroubleGame; if (obj.offsetParent) { do { curleft += obj.offsetLeft; curtop += obj.offsetTop; } while (obj = obj.offsetParent); } theTankTroubleGameLeft = curleft; theTankTroubleGameTop = curtop; };" + "var theTankTroubleGameLeft = 0; var theTankTroubleGameTop = 0;" + "var theTankTroubleGame = document.getElementById(\'TankTroubleGame\'); if (theTankTroubleGame == null){ theTankTroubleGame = document.getElementsByName(\'TankTroubleGame\')[0]; }" + "document.addEventListener(\'mousemove\', moveFunc, false); window.addEventListener(\'resize\', function() {setTimeout(function() { resizeFunc(); }, 100);}, false);" + "resizeFunc(); return \'OK\'; }()";
if(flash.external.ExternalInterface.available)
{
   flash.external.ExternalInterface.addCallback("setMousePos",null,setMousePos);
   if(String(flash.external.ExternalInterface.call(bigOlFunc)) == "null")
   {
   }
}
onMouseMove = function()
{
   setMousePos(_root._xmouse,_root._ymouse);
};
