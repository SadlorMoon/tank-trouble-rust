// Source: 4399_TankTroublev40.swf | DoInitAction for __Packages.Base64 (cid=410)

// --- DoInitAction #1 ---
if (!(_global.Base64)) {
    _reg1 = function() {
        super();
    };
    _global.Base64 = _reg1;
    /* extends */ _global.Base64.prototype = new Object();
    _reg2 = _reg1.prototype;
    _reg1.Encode = function(str) {
        _reg1 = new Base64();
        return _reg1.encodeBase64(str);
    };
    _reg1.Decode = function(str) {
        _reg1 = new Base64();
        return _reg1.decodeBase64(str);
    };
    _reg1.StringReplaceAll = function(source, find, replacement) {
        return source.split(find).join(replacement);
    };
    _reg1.InitReverseChars = function() {
        Base64._CharsReverseLookup = new Array();
        _reg1 = 0;
    L_00041:
        if ((_reg1 < Base64._Chars.length)) {
            Base64._CharsReverseLookup[Base64._Chars[_reg1]] = _reg1;
            _reg1 = (_reg1 + 1);
            goto L_00041;
        }
        return true;
    };
    _reg1.UrlDecode = function(str) {
        str = Base64.StringReplaceAll(str, "\\", " ");
        str = unescape(str);
        return str;
    };
    _reg1.UrlEncode = function(str) {
        str = escape(str);
        str = Base64.StringReplaceAll(str, "\\", "%2B");
        str = Base64.StringReplaceAll(str, "%20", "+");
        return str;
    };
    _reg2.setBase64Str = function(str) {
        this._base64Str = str;
        this._base64Count = 0;
    };
    _reg2.readBase64 = function() {
        if (!(this._base64Str)) {
            return Base64._EndOfInput;
        }
        if ((this._base64Count >= this._base64Str.length)) {
            return Base64._EndOfInput;
        }
        _reg2 = (this._base64Str.charCodeAt(this._base64Count) & 255);
        this._base64Count = (this._base64Count + 1);
        return _reg2;
    };
    _reg2.encodeBase64 = function(str) {
        this.setBase64Str(str);
        _reg2 = "";
        _reg3 = new Array(3);
        _reg4 = 0;
        _reg5 = false;
    L_00074:
        if (!(_reg5)) {
            _reg0 = this.readBase64();
            _reg3[0] = _reg0;
            /* expr */ (_reg0 != Base64._EndOfInput);
        }
        if (!(_reg5)) {
            _reg3[1] = this.readBase64();
            _reg3[2] = this.readBase64();
            _reg2 = (_reg2 + Base64._Chars[(_reg3[0] >> 2)]);
            if ((_reg3[1] != Base64._EndOfInput)) {
                _reg2 = (_reg2 + Base64._Chars[(((_reg3[0] << 4) & 48) | (_reg3[1] >> 4))]);
                if ((_reg3[2] != Base64._EndOfInput)) {
                    _reg2 = (_reg2 + Base64._Chars[(((_reg3[1] << 2) & 60) | (_reg3[2] >> 6))]);
                    _reg2 = (_reg2 + Base64._Chars[(_reg3[2] & 63)]);
                } else {
                    _reg2 = (_reg2 + Base64._Chars[((_reg3[1] << 2) & 60)]);
                    _reg2 = (_reg2 + "=");
                    _reg5 = true;
                }
            } else {
                _reg2 = (_reg2 + Base64._Chars[((_reg3[0] << 4) & 48)]);
                _reg2 = (_reg2 + "=");
                _reg2 = (_reg2 + "=");
                _reg5 = true;
            }
            _reg4 = (_reg4 + 4);
            if ((_reg4 >= 76)) {
                _reg2 = (_reg2 + "\n");
                _reg4 = 0;
            }
            goto L_00074;
        }
        return _reg2;
    };
    _reg2.readReverseBase64 = function() {
        if (!(this._base64Str)) {
            return Base64._EndOfInput;
        }
    L_00028:
        if (!(false)) {
            if ((this._base64Count >= this._base64Str.length)) {
                return Base64._EndOfInput;
            }
            _reg2 = this._base64Str.charAt(this._base64Count);
            this._base64Count = (this._base64Count + 1);
            if (Base64._CharsReverseLookup[_reg2]) {
                return Base64._CharsReverseLookup[_reg2];
            }
            if ((_reg2 == "A")) {
                return 0;
            }
            goto L_00028;
        }
        return Base64._EndOfInput;
    };
    _reg2.ntos = function(n) {
        _reg1 = n.toString(16);
        if ((_reg1.length == 1)) {
            _reg1 = ("0" + _reg1);
        }
        _reg1 = ("%" + _reg1);
        return unescape(_reg1);
    };
    _reg2.decodeBase64 = function(str) {
        this.setBase64Str(str);
        _reg3 = "";
        _reg2 = new Array(4);
        _reg4 = false;
    L_00057:
        if (!(_reg4)) {
            _reg0 = this.readReverseBase64();
            _reg2[0] = _reg0;
            /* expr */ (_reg0 != Base64._EndOfInput);
        }
        if (!(_reg4)) {
            _reg0 = this.readReverseBase64();
            _reg2[1] = _reg0;
            /* expr */ (_reg0 != Base64._EndOfInput);
        }
        if (!(_reg4)) {
            _reg2[2] = this.readReverseBase64();
            _reg2[3] = this.readReverseBase64();
            _reg3 = (_reg3 + this.ntos((((_reg2[0] << 2) & 255) | (_reg2[1] >> 4))));
            if ((_reg2[2] != Base64._EndOfInput)) {
                _reg3 = (_reg3 + this.ntos((((_reg2[1] << 4) & 255) | (_reg2[2] >> 2))));
                if ((_reg2[3] != Base64._EndOfInput)) {
                    _reg3 = (_reg3 + this.ntos((((_reg2[2] << 6) & 255) | _reg2[3])));
                } else {
                    _reg4 = true;
                }
            }
            _reg4 = true;
            goto L_00057;
        }
        return _reg3;
    };
    _reg2.toHex = function(n) {
        _reg3 = "";
        _reg4 = true;
        _reg1 = 32;
    L_00033:
        if ((_reg1 > 0)) {
            _reg1 = (_reg1 - 4);
            _reg2 = ((n >> _reg1) & 15);
            if ((!(_reg4) || (_reg2 != 0))) {
                _reg4 = false;
                _reg3 = (_reg3 + Base64._Digits[_reg2]);
            }
            goto L_00033;
        }
        return ((_reg3 != "") ? _reg3 : "0");
    };
    _reg2.pad = function(str, len, pad) {
        _reg2 = str;
        _reg1 = str.length;
    L_00023:
        if ((_reg1 < len)) {
            _reg2 = (pad + _reg2);
            _reg1 = (_reg1 + 1);
            goto L_00023;
        }
        return _reg2;
    };
    _reg2.encodeHex = function(str) {
        _reg3 = "";
        _reg2 = 0;
    L_00027:
        if ((_reg2 < str.length)) {
            _reg3 = (_reg3 + this.pad(this.toHex((str.charCodeAt(_reg2) & 255)), 2, "0"));
            _reg2 = (_reg2 + 1);
            goto L_00027;
        }
        return _reg3;
    };
    _reg2.decodeHex = function(str) {
        _reg4 = "";
        _reg2 = "";
        _reg3 = 0;
    L_00037:
        if ((_reg3 < str.length)) {
            _reg2 = (_reg2 + str.charAt(_reg3));
            if ((_reg2.length == 2)) {
                _reg4 = (_reg4 + this.ntos(parseInt(("0x" + _reg2))));
                _reg2 = "";
            }
            _reg3 = (_reg3 + 1);
            goto L_00037;
        }
        return _reg4;
    };
    _reg1._EndOfInput = -1;
    _reg1._Chars = new Array("A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "+", "/");
    _reg1._CharsReverseLookupInited = Base64.InitReverseChars();
    _reg1._Digits = new Array("0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f");
    /* expr */ ASSetPropFlags(_global.Base64.prototype, null, 1);
}
