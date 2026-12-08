// Source: 4399_TankTroublev40.swf (SHA-256: beb18e24794449ac...)
// Main Timeline Frame 57

function checkForAllConnectionsClosed() {
    /* for-in enumerate */ __enum = PINGS;
    /* expr */ null;
L_00007:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg4 = _reg0;
        if (!(PINGS[_reg4].finished)) {
            if ((0 != null)) goto L_00056;
            return;
        }
        goto L_00007;
    }
    trace("All connections closed!");
    _reg3 = 10000;
    /* for-in enumerate */ __enum = PINGS;
    /* expr */ null;
L_00103:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg4 = _reg0;
        if (PINGS[_reg4].succeeded) {
            _reg2 = (PINGS[_reg4].pingIn - PINGS[_reg4].pingOut);
            trace(((("CONSIDERING HOST " + _reg4) + " with ping: ") + _reg2));
            if ((_reg2 < _reg3)) {
                _reg3 = _reg2;
                _root.SELECTEDHOST = _reg4;
                _root.SELECTEDCOUNTRY = PINGS[_reg4].country;
            }
        }
        goto L_00103;
    }
    if ((_root.SELECTEDHOST != "")) {
        trace(("FOUND HOST: " + _root.SELECTEDHOST));
        play();
    } else {
        displayErrorMessage("Couldn't find any game server. Please wait a while and try again.");
    }
}
function insertContactingServerIcon() {
    _reg3 = _root.attachMovie("serverInfo", "contactingServerIcon", _root.getNextHighestDepth());
    _reg3._x = (((Stage.width / 2) - (_reg3._width / 2)) + 20);
    _reg3._y = (Stage.height / 2);
    _reg3._alpha = -30;
    _reg3.remove = false;
    _reg3.balls._rotation = 0;
    _reg3.onEnterFrame = function() {
        this.balls._rotation = (this.balls._rotation + 4);
        if (this.remove) {
            this._alpha = (this._alpha - 10);
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
    };
}
function removeContactingServerIcon() {
    _root.contactingServerIcon.remove = true;
}
function insertMessagesPanel() {
    _reg2 = _root.attachMovie("chatMessagesPanel", "chatMessagesPanel", _root.getNextHighestDepth());
    _reg2._x = (Stage.width / 2);
    _reg2._y = 10;
}
function displayErrorMessage(message) {
    _root.chatMessagesPanel.insertMessage(message, "error", "Error");
    trace(("DISPLAYING ERROR MESSAGE: " + message));
}
stop();
_root.leaveGame._visible = false;
var HOSTNAMES = new Array("dk1.multiplayer.tanktrouble.com", "de1.multiplayer.tanktrouble.com", "uk1.multiplayer.tanktrouble.com", "us1.multiplayer.tanktrouble.com", "nz1.multiplayer.tanktrouble.com");
var HOSTCOUNTRIES = new Array("Denmark", "Germany", "Great Britain", "United States, CA", "New Zealand");
if (DEBUG) {
    HOSTNAMES = new Array("localhost", "127.0.0.1");
    HOSTCOUNTRIES = new Array("Denmark", "Great Britain");
}
var PORT = 12321;
var SELECTEDHOST = "";
var PINGS = new Object();
var connections = new Array(HOSTNAMES.length);
var i = 0;
L_02293:
if ((i < HOSTNAMES.length)) {
    PINGS[HOSTNAMES[i]] = new Object();
    PINGS[HOSTNAMES[i]].succeeded = false;
    PINGS[HOSTNAMES[i]].finished = false;
    PINGS[HOSTNAMES[i]].country = HOSTCOUNTRIES[i];
    connections[i] = new XMLSocket();
    connections[i].hostName = HOSTNAMES[i];
    connections[i].onXML = function(doc) {
        trace(((("Received PING XML from " + this.hostName) + ": ") + doc));
        PINGS[this.hostName].pingIn = new Date().getTime();
        PINGS[this.hostName].succeeded = true;
        PINGS[this.hostName].finished = true;
        this.close();
        trace(("Closed connection to: " + this.hostName));
        checkForAllConnectionsClosed();
    };
    connections[i].onConnect = function(success) {
        if (success) {
            _reg4 = new XML();
            _reg3 = new XMLNode(1, "message");
            _reg3.attributes.type = "ping";
            _reg5 = (((((("{" + new Date().getTime()) + "-") + random(100)) + "-") + _root.loginInfo.p1n) + "}");
            _reg3.attributes.id = _reg5;
            _reg4.appendChild(_reg3);
            PINGS[this.hostName].pingOut = new Date().getTime();
            this.send(_reg4);
            trace(((("Sending PING XML to " + this.hostName) + ": ") + _reg4));
        } else {
            trace(("Failed to connect to " + this.hostName));
            PINGS[this.hostName].finished = true;
            checkForAllConnectionsClosed();
        }
    };
    connections[i].connect(HOSTNAMES[i], PORT);
    i = (i + 1);
    goto L_02293;
}
insertContactingServerIcon();
insertMessagesPanel();
