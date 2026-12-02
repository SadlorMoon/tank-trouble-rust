stop();
player1Joined = false;
player2Joined = false;
player3Joined = false;
onKeyDown = function()
{
   var _loc2_;
   if(Key.getCode() == 81)
   {
      if(!player1Joined)
      {
         if(_root.soundOn)
         {
            _root.soundClick.start();
         }
      }
      _loc2_ = new Color(player1Controls.background);
      _loc2_.setRGB(16711680);
      player1Controls.fireButton.gotoAndStop(1);
      _loc2_ = new Color(player1Controls.fireButton.background);
      _loc2_.setRGB(16711680);
      player1Controls.activateText.text = "";
      player1Joined = true;
   }
   if(Key.getCode() == 77)
   {
      if(!player2Joined)
      {
         if(_root.soundOn)
         {
            _root.soundClick.start();
         }
      }
      _loc2_ = new Color(player2Controls.background);
      _loc2_.setRGB(65280);
      player2Controls.fireButton.gotoAndStop(1);
      _loc2_ = new Color(player2Controls.fireButton.background);
      _loc2_.setRGB(65280);
      player2Controls.activateText.text = "";
      player2Joined = true;
   }
};
Key.addListener(this);
onEnterFrame = function()
{
   if(player1Joined && player2Joined && player3Joined)
   {
      Key.removeListener(this);
      onMouseDown = undefined;
      play();
      _root.TANKS = 3;
      _root.loginInfo.p1n = "Player 1";
      _root.loginInfo.p1e = 0;
      _root.loginInfo.p1trac = 16711680;
      _root.loginInfo.p1turc = 16711680;
      _root.loginInfo.p1ta = 0;
      _root.loginInfo.p1bara = 0;
      _root.loginInfo.p1fa = 0;
      _root.loginInfo.p1baca = 0;
      _root.loginInfo.p1bad = 0;
      _root.loginInfo.p2n = "Player 2";
      _root.loginInfo.p2e = 0;
      _root.loginInfo.p2trac = 65280;
      _root.loginInfo.p2turc = 65280;
      _root.loginInfo.p2ta = 0;
      _root.loginInfo.p2bara = 0;
      _root.loginInfo.p2fa = 0;
      _root.loginInfo.p2baca = 0;
      _root.loginInfo.p2bad = 0;
      _root.loginInfo.p3n = "Player 3";
      _root.loginInfo.p3e = 0;
      _root.loginInfo.p3trac = 255;
      _root.loginInfo.p3turc = 255;
      _root.loginInfo.p3ta = 0;
      _root.loginInfo.p3bara = 0;
      _root.loginInfo.p3fa = 0;
      _root.loginInfo.p3baca = 0;
      _root.loginInfo.p3bad = 0;
      _root.loginInfo.playerNumToControlNum = new Array(3);
      _root.loginInfo.playerNumToControlNum[0] = 0;
      _root.loginInfo.playerNumToControlNum[1] = 1;
      _root.loginInfo.playerNumToControlNum[2] = 2;
      _root.loginInfo.actualRankedPlayers = new Array(3);
      _root.loginInfo.actualRankedPlayers[0] = false;
      _root.loginInfo.actualRankedPlayers[1] = false;
      _root.loginInfo.actualRankedPlayers[2] = false;
      _root.onEnterFrame = undefined;
   }
};
onMouseDown = function()
{
   var _loc2_;
   if(!player3Joined && !_root.sound.hitTest(_root._xmouse,_root._ymouse,false) && !_root.settings.hitTest(_root._xmouse,_root._ymouse,false))
   {
      if(_root.soundOn)
      {
         _root.soundClick.start();
      }
      _loc2_ = new Color(player3Controls.background);
      _loc2_.setRGB(255);
      player3Controls.fireButton.gotoAndStop(1);
      _loc2_ = new Color(player3Controls.fireButton.background);
      _loc2_.setRGB(255);
      player3Controls.activateText.text = "";
      player3Joined = true;
   }
};
