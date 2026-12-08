// Source: 4399_TankTroublev40.swf | DefineSprite 'chatMessagesPanel' (cid=41, frames=1)

// --- Frame 1 ---
function insertMessage(message, type, sender) {
    _reg2 = this.attachMovie("chatMessagePanel", ("chatMessagePanel" + this.getNextHighestDepth()), this.getNextHighestDepth());
    _reg2.message.text = "";
    if ((((type == "chat") || (type == "gamechat")) && (sender != ""))) {
        message = (((sender + " says '") + message) + "'");
    } else {
        if (((type == "privatechat") && (sender != ""))) {
            message = (((sender + " whispers '") + message) + "'");
        }
    }
    _reg3 = message.split(" ");
L_00225:
    if ((_reg3.length > 0)) {
        _reg2.message.text = (_reg2.message.text + (_reg3[0] + " "));
        if ((_reg2.message.textWidth >= 540)) {
            /* op 0x14 @ 00353 */
            /* op 0x14 @ 00369 */
            _reg2.message.text = _reg2.message.text.substr(0, ((_reg2.message.text - _reg3[0]) - 1));
            insertMessage(_reg3.join(" "), type, "");
            goto L_00479;
            goto L_00225;
        }
        _reg3.shift();
        goto L_00225;
    }
    _reg2.background.gotoAndStop(type);
    _reg2.lifeTime = 300;
    _reg2.x = 0;
    _reg2.y = ((0 - messageHeight) + ((messages[0] == undefined) ? 0 : messages[0].y));
    _reg2._x = _reg2.x;
    _reg2._y = _reg2.y;
    _reg2._alpha = 0;
    messages.unshift(_reg2);
}
var messages = new Array();
var messageHeight = 35;
var remove = false;
var removeCount = 100;
onEnterFrame = function() {
    this.swapDepths(_root.getNextHighestDepth());
    if (remove) {
        removeCount = (removeCount - 10);
        _reg3 = 0;
    L_00078:
        if ((_reg3 < messages.length)) {
            messages[_reg3]._alpha = Math.min(removeCount, messages[_reg3]._alpha);
            _reg3 = (_reg3 + 1);
            goto L_00078;
        }
        if ((removeCount <= 0)) {
            this.removeMovieClip();
        }
    } else {
        _reg3 = 0;
    L_00237:
        if ((_reg3 < messages.length)) {
            if ((messages[_reg3].y > -5)) {
                messages[_reg3].lifeTime = (messages[_reg3].lifeTime - 1);
                if ((messages[_reg3].lifeTime > 0)) {
                    messages[_reg3]._alpha = Math.min(100, (messages[_reg3]._alpha + 20));
                }
            }
            if ((((_reg3 * messageHeight) + 5) > messages[_reg3].y)) {
                messages[_reg3].y = (messages[_reg3].y + 2);
                messages[_reg3]._y = messages[_reg3].y;
            }
            _reg3 = (_reg3 + 1);
            goto L_00237;
        }
        if ((messages.length > 0)) {
            if ((messages[(messages.length - 1)].y > 200)) {
                messages[(messages.length - 1)].lifeTime = 0;
            }
            if ((messages[(messages.length - 1)].lifeTime <= 0)) {
                messages[(messages.length - 1)]._alpha = (messages[(messages.length - 1)]._alpha - 20);
                if ((messages[(messages.length - 1)]._alpha <= 0)) {
                    messages[(messages.length - 1)].removeMovieClip();
                    messages.pop();
                }
            }
        }
    }
};
