function checkForAllConnectionsClosed()
{
   for(var _loc4_ in PINGS)
   {
      if(!PINGS[_loc4_].finished)
      {
         return undefined;
      }
   }
   trace("All connections closed!");
   var _loc3_ = 10000;
   var _loc2_;
   for(_loc4_ in PINGS)
   {
      if(PINGS[_loc4_].succeeded)
      {
         _loc2_ = PINGS[_loc4_].pingIn - PINGS[_loc4_].pingOut;
         trace("CONSIDERING HOST " + _loc4_ + " with ping: " + _loc2_);
         if(_loc2_ < _loc3_)
         {
            _loc3_ = _loc2_;
            _root.SELECTEDHOST = _loc4_;
            _root.SELECTEDCOUNTRY = PINGS[_loc4_].country;
         }
      }
   }
   if(_root.SELECTEDHOST != "")
   {
      trace("FOUND HOST: " + _root.SELECTEDHOST);
      play();
   }
   else
   {
      displayErrorMessage("Couldn\'t find any game server. Please wait a while and try again.");
   }
}
function insertContactingServerIcon()
{
   var _loc3_ = _root.attachMovie("serverInfo","contactingServerIcon",_root.getNextHighestDepth());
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
function removeContactingServerIcon()
{
   _root.contactingServerIcon.remove = true;
}
function insertMessagesPanel()
{
   var _loc2_ = _root.attachMovie("chatMessagesPanel","chatMessagesPanel",_root.getNextHighestDepth());
   _loc2_._x = Stage.width / 2;
   _loc2_._y = 10;
}
function displayErrorMessage(message)
{
   _root.chatMessagesPanel.insertMessage(message,"error","Error");
   trace("DISPLAYING ERROR MESSAGE: " + message);
}
stop();
_root.leaveGame._visible = false;
var HOSTNAMES = new Array("dk1.multiplayer.tanktrouble.com","de1.multiplayer.tanktrouble.com","uk1.multiplayer.tanktrouble.com","us1.multiplayer.tanktrouble.com","nz1.multiplayer.tanktrouble.com");
var HOSTCOUNTRIES = new Array("Denmark","Germany","Great Britain","United States, CA","New Zealand");
if(DEBUG)
{
   HOSTNAMES = new Array("localhost","127.0.0.1");
   HOSTCOUNTRIES = new Array("Denmark","Great Britain");
}
var PORT = 12321;
var SELECTEDHOST = "";
var PINGS = new Object();
var connections = new Array(HOSTNAMES.length);
var i = 0;
while(i < HOSTNAMES.length)
{
   PINGS[HOSTNAMES[i]] = new Object();
   PINGS[HOSTNAMES[i]].succeeded = false;
   PINGS[HOSTNAMES[i]].finished = false;
   PINGS[HOSTNAMES[i]].country = HOSTCOUNTRIES[i];
   connections[i] = new XMLSocket();
   connections[i].hostName = HOSTNAMES[i];
   connections[i].onXML = function(doc)
   {
      trace("Received PING XML from " + this.hostName + ": " + doc);
      PINGS[this.hostName].pingIn = new Date().getTime();
      PINGS[this.hostName].succeeded = true;
      PINGS[this.hostName].finished = true;
      this.close();
      trace("Closed connection to: " + this.hostName);
      checkForAllConnectionsClosed();
   };
   connections[i].onConnect = function(success)
   {
      var _loc4_;
      var _loc3_;
      var _loc5_;
      if(success)
      {
         _loc4_ = new XML();
         _loc3_ = new XMLNode(1,"message");
         _loc3_.attributes.type = "ping";
         _loc5_ = "{" + new Date().getTime() + "-" + random(100) + "-" + _root.loginInfo.p1n + "}";
         _loc3_.attributes.id = _loc5_;
         _loc4_.appendChild(_loc3_);
         PINGS[this.hostName].pingOut = new Date().getTime();
         this.send(_loc4_);
         trace("Sending PING XML to " + this.hostName + ": " + _loc4_);
      }
      else
      {
         trace("Failed to connect to " + this.hostName);
         PINGS[this.hostName].finished = true;
         checkForAllConnectionsClosed();
      }
   };
   connections[i].connect(HOSTNAMES[i],PORT);
   i++;
}
insertContactingServerIcon();
insertMessagesPanel();
