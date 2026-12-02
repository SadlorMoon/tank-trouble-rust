initialX = _X;
initialY = _Y;
initialRot = _rotation;
x = _X;
y = _Y;
rot = _rotation;
scale = _xscale;
targetX = _X;
targetY = _Y;
targetRot = _rotation;
animTime = Math.random() * 3.14;
remove = false;
active = false;
pressedEarlier = false;
messageType = "room";
messageReceiver = "";
var curseWords = new Array("fuck","shit","bitch","cunt");
message.onSetFocus = function(oldFocus)
{
   Key.removeListener(_root.settings);
   Key.removeListener(_root.sound);
   Key.removeListener(_root.leaveGame);
};
message.onKillFocus = function(newFocus)
{
   Key.addListener(_root.settings);
   Key.addListener(_root.sound);
   Key.addListener(_root.leaveGame);
};
onEnterFrame = function()
{
   this.swapDepths(_root.getNextHighestDepth());
   animTime += 0.075;
   if(!remove && active)
   {
      targetX = initialX + Math.sin(animTime * 0.77) * 1.5;
      targetY = initialY + Math.cos(animTime * 0.37) * 1.5;
      targetRot = initialRot + Math.sin(animTime * 0.47) * 1.5;
      targetScale = initialScale + Math.cos(animTime * 0.27) * 1.5;
   }
   else
   {
      targetScale = 0;
   }
   x += (targetX - x) * 0.7;
   y += (targetY - y) * 0.7;
   rot += (targetRot - rot) * 0.7;
   scale += (targetScale - scale) * 0.7;
   _X = x;
   _Y = y;
   _rotation = rot;
   _xscale = scale;
   _yscale = scale;
   if(_xscale < 0)
   {
      _xscale = 0;
      _yscale = _xscale;
      scale = 0;
   }
   if(remove && scale <= 1)
   {
      this.removeMovieClip();
   }
};
message.onChanged = function(changedField)
{
   while(changedField.textWidth > 410)
   {
      changedField.text = changedField.text.substr(0,length(changedField.text) - 1);
   }
   changedField.hscroll = 0;
   var _loc3_;
   if(active)
   {
      if(changedField.text.substr(0,3) == "/r ")
      {
         if(_root.PREVIOUS_PRIVATE_SENDER != undefined)
         {
            messageType = "private";
            background.gotoAndStop(3);
            messageReceiver = _root.PREVIOUS_PRIVATE_SENDER;
            changedField.text = changedField.text.slice(3);
         }
      }
      if(changedField.text.substr(0,3) == "/p ")
      {
         messageType = "room";
         background.gotoAndStop(1);
         changedField.text = changedField.text.slice(3);
      }
      if(changedField.text.substr(0,3) == "/g ")
      {
         if(_root.STATE >= 6)
         {
            messageType = "game";
            background.gotoAndStop(2);
            changedField.text = changedField.text.slice(3);
         }
      }
      if(changedField.text.substr(0,3) == "/w ")
      {
         if(changedField.text.indexOf(" ",3) > 0)
         {
            _loc3_ = changedField.text.substring(3,changedField.text.indexOf(" ",3));
            if(_root.loginInfo.p1n != _loc3_)
            {
               messageType = "private";
               background.gotoAndStop(3);
               messageReceiver = _loc3_;
               changedField.text = changedField.text.slice(3 + _loc3_.length + 1);
            }
         }
      }
   }
};
onKeyDown = function()
{
   var _loc4_;
   var _loc5_;
   var _loc6_;
   var _loc3_;
   var _loc7_;
   var _loc10_;
   var _loc8_;
   var _loc9_;
   var _loc11_;
   if(Key.isDown(13) && !pressedEarlier)
   {
      pressedEarlier = true;
      active = !active;
      if(active)
      {
         this.message.text = "";
         Selection.setFocus(message);
         if(_root.STATE >= 6)
         {
            messageType = "game";
            background.gotoAndStop(2);
         }
         else
         {
            messageType = "room";
            background.gotoAndStop(1);
         }
         messageReceiver = "";
      }
      else
      {
         _loc4_ = this.message.text.trim();
         if(length(_loc4_) > 0)
         {
            _loc5_ = _loc4_.toLowerCase();
            _loc6_ = -1;
            _loc3_ = 0;
            while(_loc3_ < curseWords.length)
            {
               while(true)
               {
                  _loc6_ = _loc5_.indexOf(curseWords[_loc3_]);
                  if(_loc5_.indexOf(curseWords[_loc3_]) < 0)
                  {
                     break;
                  }
                  _loc4_ = _loc4_.slice(0,_loc6_) + "%@#$" + _loc4_.slice(_loc6_ + length(curseWords[_loc3_]));
                  _loc5_ = _loc4_.toLowerCase();
               }
               _loc3_ = _loc3_ + 1;
            }
            if(_loc4_ == "/h")
            {
               _root.chatMessagesPanel.insertMessage("Type \'/p \' to send a public message","info","System");
               _root.chatMessagesPanel.insertMessage("Type \'/g \' to send a game message","info","System");
               _root.chatMessagesPanel.insertMessage("Type \'/w <username> \' to send a private message","info","System");
               _root.chatMessagesPanel.insertMessage("Type \'/r \' to reply to a private message","info","System");
               return undefined;
            }
            switch(messageType)
            {
               case "room":
                  var message = new XML();
                  _loc7_ = new XMLNode(1,"message");
                  _loc7_.attributes.type = "chat";
                  _loc10_ = "{" + new Date().getTime() + "-" + _root.loginInfo.p1n + "}";
                  _loc7_.attributes.id = _loc10_;
                  message.appendChild(_loc7_);
                  _loc8_ = new XMLNode(1,"text");
                  _loc8_.appendChild(new XMLNode(3,_loc4_));
                  _loc7_.appendChild(_loc8_);
                  _loc9_ = new XMLNode(1,"sender");
                  _loc9_.appendChild(new XMLNode(3,_root.loginInfo.p1n));
                  _loc7_.appendChild(_loc9_);
                  _root.connection.send(message);
                  break;
               case "private":
                  var message = new XML();
                  _loc7_ = new XMLNode(1,"message");
                  _loc7_.attributes.type = "playerchat";
                  _loc10_ = "{" + new Date().getTime() + "-" + _root.loginInfo.p1n + "}";
                  _loc7_.attributes.id = _loc10_;
                  message.appendChild(_loc7_);
                  _loc8_ = new XMLNode(1,"text");
                  _loc8_.appendChild(new XMLNode(3,_loc4_));
                  _loc7_.appendChild(_loc8_);
                  _loc11_ = new XMLNode(1,"recipientplayerid");
                  _loc11_.appendChild(new XMLNode(3,messageReceiver));
                  _loc7_.appendChild(_loc11_);
                  _loc9_ = new XMLNode(1,"sender");
                  _loc9_.appendChild(new XMLNode(3,_root.loginInfo.p1n));
                  _loc7_.appendChild(_loc9_);
                  _root.connection.send(message);
                  break;
               case "game":
                  var message = new XML();
                  _loc7_ = new XMLNode(1,"message");
                  _loc7_.attributes.type = "gamechat";
                  _loc10_ = "{" + new Date().getTime() + "-" + _root.loginInfo.p1n + "}";
                  _loc7_.attributes.id = _loc10_;
                  message.appendChild(_loc7_);
                  _loc8_ = new XMLNode(1,"text");
                  _loc8_.appendChild(new XMLNode(3,_loc4_));
                  _loc7_.appendChild(_loc8_);
                  _loc9_ = new XMLNode(1,"sender");
                  _loc9_.appendChild(new XMLNode(3,_root.loginInfo.p1n));
                  _loc7_.appendChild(_loc9_);
                  _root.connection.send(message);
            }
         }
         Selection.setFocus(null);
      }
   }
};
onKeyUp = function()
{
   if(!Key.isDown(13))
   {
      pressedEarlier = false;
   }
};
Key.addListener(this);
