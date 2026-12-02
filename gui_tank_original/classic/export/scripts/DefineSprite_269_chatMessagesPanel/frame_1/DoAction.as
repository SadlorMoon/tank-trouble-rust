function insertMessage(message, type, sender)
{
   var _loc2_ = this.attachMovie("chatMessagePanel","chatMessagePanel" + this.getNextHighestDepth(),this.getNextHighestDepth());
   _loc2_.message.text = "";
   if((type == "chat" || type == "gamechat") && sender != "")
   {
      message = sender + " says \'" + message + "\'";
   }
   else if(type == "privatechat" && sender != "")
   {
      message = sender + " whispers \'" + message + "\'";
   }
   var _loc3_ = message.split(" ");
   while(_loc3_.length > 0)
   {
      _loc2_.message.text += _loc3_[0] + " ";
      if(_loc2_.message.textWidth >= 540)
      {
         _loc2_.message.text = _loc2_.message.text.substr(0,length(_loc2_.message.text) - length(_loc3_[0]) - 1);
         insertMessage(_loc3_.join(" "),type,"");
         break;
      }
      _loc3_.shift();
   }
   _loc2_.background.gotoAndStop(type);
   _loc2_.lifeTime = 300;
   _loc2_.x = 0;
   _loc2_.y = - messageHeight + (messages[0] == undefined ? 0 : messages[0].y);
   _loc2_._x = _loc2_.x;
   _loc2_._y = _loc2_.y;
   _loc2_._alpha = 0;
   messages.unshift(_loc2_);
}
var messages = new Array();
var messageHeight = 35;
var remove = false;
var removeCount = 100;
onEnterFrame = function()
{
   this.swapDepths(_root.getNextHighestDepth());
   var _loc3_;
   if(remove)
   {
      removeCount -= 10;
      _loc3_ = 0;
      while(_loc3_ < messages.length)
      {
         messages[_loc3_]._alpha = Math.min(removeCount,messages[_loc3_]._alpha);
         _loc3_ = _loc3_ + 1;
      }
      if(removeCount <= 0)
      {
         this.removeMovieClip();
      }
   }
   else
   {
      _loc3_ = 0;
      while(_loc3_ < messages.length)
      {
         if(messages[_loc3_].y > -5)
         {
            messages[_loc3_].lifeTime--;
            if(messages[_loc3_].lifeTime > 0)
            {
               messages[_loc3_]._alpha = Math.min(100,messages[_loc3_]._alpha + 20);
            }
         }
         if(_loc3_ * messageHeight + 5 > messages[_loc3_].y)
         {
            messages[_loc3_].y += 2;
            messages[_loc3_]._y = messages[_loc3_].y;
         }
         _loc3_ = _loc3_ + 1;
      }
      if(messages.length > 0)
      {
         if(messages[messages.length - 1].y > 200)
         {
            messages[messages.length - 1].lifeTime = 0;
         }
         if(messages[messages.length - 1].lifeTime <= 0)
         {
            messages[messages.length - 1]._alpha -= 20;
            if(messages[messages.length - 1]._alpha <= 0)
            {
               messages[messages.length - 1].removeMovieClip();
               messages.pop();
            }
         }
      }
   }
};
