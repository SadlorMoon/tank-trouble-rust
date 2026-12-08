// Source: 4399_TankTroublev40.swf | DoInitAction for __Packages.MazeDataLoader (cid=412)

// --- DoInitAction #1 ---
if (!(_global.MazeDataLoader)) {
    _reg1 = function() {
        super();
        this.loader = new LoadVars();
    };
    _global.MazeDataLoader = _reg1;
    /* extends */ _global.MazeDataLoader.prototype = new Object();
    _reg2 = _reg1.prototype;
    _reg2.loadData = function(query, data, dataIndex) {
        this.loader.onLoad = function(success) {
            if (success) {
                data[dataIndex] = MazeDataLoader.decodeMessage(this.r);
            }
        };
        this.loader.load(query);
    };
    _reg1.decodeMessage = function(m) {
        _reg4 = {};
        _reg3 = Base64.Decode(m).split("&");
        _reg1 = 0;
    L_00072:
        if ((_reg1 < _reg3.length)) {
            _reg2 = _reg3[_reg1].split("=");
            _reg4[_reg2[0]] = _reg2[1];
            _reg1 = (_reg1 + 1);
            goto L_00072;
        }
        return _reg4;
    };
    /* expr */ ASSetPropFlags(_global.MazeDataLoader.prototype, null, 1);
}
