onClipEvent(mouseMove){
   this.hitCheck = this.hitTest(_root._xmouse,_root._ymouse);
   if(this.hitCheck && !this.active)
   {
      this.active = true;
      this.activeCountdown = 30;
      var count = 1;
      for(var ping in _root.PINGS)
      {
         if(_root.PINGS[ping].succeeded && ping != _root.SELECTEDHOST)
         {
            count++;
         }
      }
      var index = 1;
      for(var ping in _root.PINGS)
      {
         if(_root.PINGS[ping].succeeded && ping != _root.SELECTEDHOST)
         {
            var pingInfo = _root.PINGS[ping];
            var pingTime = pingInfo.pingIn - pingInfo.pingOut;
            trace("DISPLAYING HOST OPTION " + ping + " with ping: " + pingTime);
            flagAndTextOption = _parent.attachMovie("flagAndText","flagAndText" + index,_parent.getNextHighestDepth());
            flagAndTextOption._x = 0;
            flagAndTextOption._y = (- index) * 20;
            flagAndTextOption.delay = index * 2;
            flagAndTextOption._alpha = 0;
            flagAndTextOption.flag.gotoAndStop(_root.PINGS[ping].country);
            flagAndTextOption.message.text = "";
            flagAndTextOption.active = false;
            flagAndTextOption.host = ping;
            flagAndTextOption.country = pingInfo.country;
            flagAndTextOption.remove = false;
            if(pingTime < 40)
            {
               flagAndTextOption.latency.gotoAndStop(1);
            }
            else if(pingTime < 100)
            {
               flagAndTextOption.latency.gotoAndStop(2);
            }
            else if(pingTime < 200)
            {
               flagAndTextOption.latency.gotoAndStop(3);
            }
            else
            {
               flagAndTextOption.latency.gotoAndStop(4);
            }
            flagAndTextOption.onMouseDown = function()
            {
               this.hitCheck = this.flag.hitTest(_root._xmouse,_root._ymouse);
               if(this.hitCheck && this.active)
               {
                  _root.SELECTEDHOST = this.host;
                  _root.HOST = this.host;
                  _root.SELECTEDCOUNTRY = this.country;
                  _root.connection.close();
                  trace("Connection closed");
                  _root.MASTER = false;
                  _root.leaveGameRequested = false;
                  _root.leaveGame._visible = false;
                  _root.cleanUpRound();
                  _root.removeScoreboards();
                  _root.clearGameState();
                  _root.removeGamePanels();
                  _root.removeChatPanel();
                  _root.removeContactingServerIcon();
                  _root.removeWaitingIcon();
                  _root.chatMessagesPanel.insertMessage("Closed connection to server","info","System");
                  _root.STATE = 0;
                  _root.insertContactingServerIcon();
                  if(!_root.connection.connect(_root.HOST,_root.PORT))
                  {
                     displayErrorMessage("Couldn\'t connect to game server. Please wait a while and try again");
                  }
                  _root.removeVariousUI();
               }
            };
            flagAndTextOption.onEnterFrame = function()
            {
               if(this.delay > 0)
               {
                  this.delay = this.delay - 1;
               }
               else
               {
                  if(!this.remove)
                  {
                     this._alpha = Math.min(100,this._alpha + 25);
                  }
                  else
                  {
                     this._alpha = Math.max(0,this._alpha - 35);
                  }
                  this.hitCheck = this.flag.hitTest(_root._xmouse,_root._ymouse);
                  if(this.hitCheck)
                  {
                     activeCountdown = 30;
                  }
                  if(this.hitCheck && !this.active && this._alpha == 100 && !this.remove)
                  {
                     this.active = true;
                     this.flag.gotoAndStop(this.flag._currentframe + 1);
                     this.flag._xscale = 30;
                     this.flag._yscale = 30;
                     this.message.text = "Switch to " + this.country;
                  }
                  else if(!this.hitCheck && this.active)
                  {
                     this.active = false;
                     this.flag.gotoAndStop(this.flag._currentframe - 1);
                     this.flag._xscale = 25;
                     this.flag._yscale = 25;
                     this.message.text = "";
                  }
               }
               if(this.remove && this._alpha == 0)
               {
                  this.removeMovieClip();
               }
            };
            index++;
         }
      }
   }
}
