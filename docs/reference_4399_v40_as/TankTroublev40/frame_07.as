// Source: 4399_TankTroublev40.swf (SHA-256: beb18e24794449ac...)
// Main Timeline Frame 7

stop();
player1Joined = false;
onKeyDown = function() {
    if ((Key.getCode() == 77)) {
        if (!(player1Joined)) {
            if (_root.soundOn) {
                _root.soundClick.start();
            }
        }
        _reg2 = new Color(player1Controls.background);
        _reg2.setRGB(16711680);
        player1Controls.fireButton.gotoAndStop(1);
        _reg2 = new Color(player1Controls.fireButton.background);
        _reg2.setRGB(16711680);
        player1Controls.activateText.text = "";
        player1Joined = true;
    }
};
Key.addListener(this);
onEnterFrame = function() {
    if (player1Joined) {
        Key.removeListener(this);
        play();
        _root.TANKS = 2;
        _root.AIEnabled = true;
        _root.AIName = "Laika";
        _root.loginInfo.p1n = "Player 1";
        _root.loginInfo.p1e = 0;
        _root.loginInfo.p1trac = 16711680;
        _root.loginInfo.p1turc = 16711680;
        _root.loginInfo.p1ta = 0;
        _root.loginInfo.p1bara = 0;
        _root.loginInfo.p1fa = 0;
        _root.loginInfo.p1baca = 0;
        _root.loginInfo.p1bad = 0;
        _root.loginInfo.p2n = "Laika";
        _root.loginInfo.p2e = 1000;
        _root.loginInfo.p2trac = 2500134;
        _root.loginInfo.p2turc = 6710886;
        _root.loginInfo.p2ta = 0;
        _root.loginInfo.p2bara = 0;
        _root.loginInfo.p2fa = 0;
        _root.loginInfo.p2baca = 0;
        _root.loginInfo.p2bad = 0;
        _root.loginInfo.playerNumToControlNum = new Array(1);
        _root.loginInfo.playerNumToControlNum[0] = 1;
        _root.loginInfo.actualRankedPlayers = new Array(2);
        _root.loginInfo.actualRankedPlayers[0] = false;
        _root.loginInfo.actualRankedPlayers[1] = true;
        _root.loginInfo.rankedMatch = true;
        _root.onEnterFrame = undefined;
    }
};
