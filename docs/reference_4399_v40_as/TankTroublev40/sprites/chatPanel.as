// Source: 4399_TankTroublev40.swf | DefineSprite 'chatPanel' (cid=48, frames=1)

// --- Frame 1 ---
initialX = _x;
initialY = _y;
initialRot = _rotation;
x = _x;
y = _y;
rot = _rotation;
scale = _xscale;
targetX = _x;
targetY = _y;
targetRot = _rotation;
animTime = (Math.random() * 3.14);
remove = false;
active = false;
pressedEarlier = false;
messageType = "room";
messageReceiver = "";
var curseWords = new Array("fuck", "shit", "bitch", "cunt");
message.onSetFocus = function(oldFocus) {
    Key.removeListener(_root.settings);
    Key.removeListener(_root.sound);
    Key.removeListener(_root.leaveGame);
};
message.onKillFocus = function(newFocus) {
    Key.addListener(_root.settings);
    Key.addListener(_root.sound);
    Key.addListener(_root.leaveGame);
};
onEnterFrame = function() {
    this.swapDepths(_root.getNextHighestDepth());
    animTime = (animTime + 0.075);
    if ((!(remove) && active)) {
        targetX = (initialX + (Math.sin((animTime * 0.77)) * 1.5));
        targetY = (initialY + (Math.cos((animTime * 0.37)) * 1.5));
        targetRot = (initialRot + (Math.sin((animTime * 0.47)) * 1.5));
        targetScale = (initialScale + (Math.cos((animTime * 0.27)) * 1.5));
    } else {
        targetScale = 0;
    }
    x = (x + ((targetX - x) * 0.7));
    y = (y + ((targetY - y) * 0.7));
    rot = (rot + ((targetRot - rot) * 0.7));
    scale = (scale + ((targetScale - scale) * 0.7));
    _x = x;
    _y = y;
    _rotation = rot;
    _xscale = scale;
    _yscale = scale;
    if ((_xscale < 0)) {
        _xscale = 0;
        _yscale = _xscale;
        scale = 0;
    }
    if ((remove && (scale <= 1))) {
        this.removeMovieClip();
    }
};
message.onChanged = function(changedField) {
    if ((changedField.textWidth > 410)) {
        /* op 0x14 @ 00035 */
        changedField.text = changedField.text.substr(0, (changedField.text - 1));
        goto L_00000;
    }
    changedField.hscroll = 0;
    if (active) {
        if ((changedField.text.substr(0, 3) == "/r ")) {
            if ((_root.PREVIOUS_PRIVATE_SENDER != undefined)) {
                messageType = "private";
                background.gotoAndStop(3);
                messageReceiver = _root.PREVIOUS_PRIVATE_SENDER;
                changedField.text = changedField.text.slice(3);
            }
        }
        if ((changedField.text.substr(0, 3) == "/p ")) {
            messageType = "room";
            background.gotoAndStop(1);
            changedField.text = changedField.text.slice(3);
        }
        if ((changedField.text.substr(0, 3) == "/g ")) {
            if ((_root.STATE >= 6)) {
                messageType = "game";
                background.gotoAndStop(2);
                changedField.text = changedField.text.slice(3);
            }
        }
        if ((changedField.text.substr(0, 3) == "/w ")) {
            if ((changedField.text.indexOf(" ", 3) > 0)) {
                _reg3 = changedField.text.substring(3, changedField.text.indexOf(" ", 3));
                if ((_root.loginInfo.p1n != _reg3)) {
                    messageType = "private";
                    background.gotoAndStop(3);
                    messageReceiver = _reg3;
                    changedField.text = changedField.text.slice(((3 + _reg3.length) + 1));
                }
            }
        }
    }
};
onKeyDown = function() {
    if ((Key.isDown(13) && !(pressedEarlier))) {
        pressedEarlier = true;
        active = !(active);
        if (active) {
            this.message.text = "";
            Selection.setFocus(message);
            if ((_root.STATE >= 6)) {
                messageType = "game";
                background.gotoAndStop(2);
            } else {
                messageType = "room";
                background.gotoAndStop(1);
            }
            messageReceiver = "";
        } else {
            _reg4 = this.message.text.trim();
            /* op 0x14 @ 00256 */
            if ((_reg4 > 0)) {
                _reg5 = _reg4.toLowerCase();
                _reg6 = -1;
                _reg3 = 0;
            L_00328:
                if ((_reg3 < curseWords.length)) {
                    _reg6 = _reg5.indexOf(curseWords[_reg3]);
                    if ((_reg5.indexOf(curseWords[_reg3]) >= 0)) {
                        /* op 0x14 @ 00468 */
                        _reg4 = ((_reg4.slice(0, _reg6) + "%@#$") + _reg4.slice((_reg6 + curseWords[_reg3])));
                        _reg5 = _reg4.toLowerCase();
                        goto L_00349;
                    }
                    _reg3 = (_reg3 + 1);
                    goto L_00328;
                }
                if ((_reg4 == "/h")) {
                    _root.chatMessagesPanel.insertMessage("Type '/p ' to send a public message", "info", "System");
                    _root.chatMessagesPanel.insertMessage("Type '/g ' to send a game message", "info", "System");
                    _root.chatMessagesPanel.insertMessage("Type '/w <username> ' to send a private message", "info", "System");
                    _root.chatMessagesPanel.insertMessage("Type '/r ' to reply to a private message", "info", "System");
                    return;
                }
                _reg0 = messageType;
                if ((_reg0 !== "room")) {
                    if ((_reg0 === "private")) goto L_01050;
                    if ((_reg0 === "game")) goto L_01468;
                } else {
                    var message = new XML();
                    _reg7 = new XMLNode(1, "message");
                    _reg7.attributes.type = "chat";
                    _reg10 = (((("{" + new Date().getTime()) + "-") + _root.loginInfo.p1n) + "}");
                    _reg7.attributes.id = _reg10;
                    message.appendChild(_reg7);
                    _reg8 = new XMLNode(1, "text");
                    _reg8.appendChild(new XMLNode(3, _reg4));
                    _reg7.appendChild(_reg8);
                    _reg9 = new XMLNode(1, "sender");
                    _reg9.appendChild(new XMLNode(3, _root.loginInfo.p1n));
                    _reg7.appendChild(_reg9);
                    _root.connection.send(message);
                    goto L_01811;
                    var message = new XML();
                    _reg7 = new XMLNode(1, "message");
                    _reg7.attributes.type = "playerchat";
                    _reg10 = (((("{" + new Date().getTime()) + "-") + _root.loginInfo.p1n) + "}");
                    _reg7.attributes.id = _reg10;
                    message.appendChild(_reg7);
                    _reg8 = new XMLNode(1, "text");
                    _reg8.appendChild(new XMLNode(3, _reg4));
                    _reg7.appendChild(_reg8);
                    _reg11 = new XMLNode(1, "recipientplayerid");
                    _reg11.appendChild(new XMLNode(3, messageReceiver));
                    _reg7.appendChild(_reg11);
                    _reg9 = new XMLNode(1, "sender");
                    _reg9.appendChild(new XMLNode(3, _root.loginInfo.p1n));
                    _reg7.appendChild(_reg9);
                    _root.connection.send(message);
                    goto L_01811;
                    var message = new XML();
                    _reg7 = new XMLNode(1, "message");
                    _reg7.attributes.type = "gamechat";
                    _reg10 = (((("{" + new Date().getTime()) + "-") + _root.loginInfo.p1n) + "}");
                    _reg7.attributes.id = _reg10;
                    message.appendChild(_reg7);
                    _reg8 = new XMLNode(1, "text");
                    _reg8.appendChild(new XMLNode(3, _reg4));
                    _reg7.appendChild(_reg8);
                    _reg9 = new XMLNode(1, "sender");
                    _reg9.appendChild(new XMLNode(3, _root.loginInfo.p1n));
                    _reg7.appendChild(_reg9);
                    _root.connection.send(message);
                }
            }
            Selection.setFocus(null);
        }
    }
};
onKeyUp = function() {
    if (!(Key.isDown(13))) {
        pressedEarlier = false;
    }
};
Key.addListener(this);
