// 从原 frame_1/DoAction.as 摘出的纯游戏配置常量与数学工具函数（已去除联网统计上报、Base64与网页外部JS钩子）
// 舞台默认基准：逻辑帧率 25.0 FPS (40ms/tick)，舞台默认尺寸可参见 XML: frameRate=25.0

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

// 默认全局设置（来自原 frame_1 L393-L401）
settingsActiveWeapons = new Array("laser","frag","gatling","homing","deathRay","mine","remote");
settingsMaxBullets = 5;
settingsMaxCrates = 3;
settingsCrateSpawnModifier = 1;
settingsPlayRandomMazes = true;
settingsPlayMyCustomMazes = true;
settingsPlayOtherCustomMazes = false;
settingsUseNewMouseControl = false;
settingsUseSmoothCollision = true;
