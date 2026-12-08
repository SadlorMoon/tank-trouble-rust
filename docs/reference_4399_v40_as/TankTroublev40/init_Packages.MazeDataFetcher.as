// Source: 4399_TankTroublev40.swf | DoInitAction for __Packages.MazeDataFetcher (cid=411)

// --- DoInitAction #1 ---
if (!(_global.MazeDataFetcher)) {
    _reg1 = function(usernames) {
        super();
        this.usernames = usernames;
        this.userCount = 0;
        _reg3 = 0;
    L_00061:
        if ((_reg3 < usernames.length)) {
            if ((usernames[_reg3] != undefined)) {
                this.userCount = (this.userCount + 1);
            }
            _reg3 = (_reg3 + 1);
            goto L_00061;
        }
        this.data = new Array(MazeDataFetcher.BUFFER_SIZE);
        this.selectedMaze = 0;
        this.playCount = 0;
        this.spawnPoints = new Array();
        this.crateSpawnPoints = new Array();
        this.grounds = new Array();
        this.loaders = new Array(MazeDataFetcher.BUFFER_SIZE);
        _reg3 = 0;
    L_00295:
        if ((_reg3 < MazeDataFetcher.BUFFER_SIZE)) {
            this.loaders[_reg3] = new MazeDataLoader();
            _reg3 = (_reg3 + 1);
            goto L_00295;
        }
        _reg3 = 0;
    L_00375:
        if ((_reg3 < MazeDataFetcher.BUFFER_SIZE)) {
            this.sendRequest(_reg3);
            _reg3 = (_reg3 + 1);
            goto L_00375;
        }
    };
    _global.MazeDataFetcher = _reg1;
    /* extends */ _global.MazeDataFetcher.prototype = new Object();
    _reg2 = _reg1.prototype;
    _reg2.createMaze = function() {
        if ((this.playCount == MazeDataFetcher.NUM_PLAYS)) {
            this.finishWithMaze();
            this.selectedMaze = ((this.selectedMaze + 1) % MazeDataFetcher.BUFFER_SIZE);
        }
        if ((this.data[this.selectedMaze] == undefined)) {
            this.sendRequest(this.selectedMaze);
            return;
        }
        if (this.data[this.selectedMaze].notFound) {
            this.sendRequest(this.selectedMaze);
            return;
        }
        _reg11 = this.data[this.selectedMaze].d.split("#");
        _reg10 = 0;
        _reg19 = 0;
        _reg10 = (_reg10 + 1);
        _reg16 = Number(_reg11[_reg10]);
        _reg10 = (_reg10 + 1);
        _reg18 = _reg11[_reg10].split("");
        _reg12 = (_reg18.length / _reg16);
        _reg7 = new Array(_reg16);
        _reg15 = 0;
    L_00376:
        if ((_reg15 < _reg16)) {
            _reg7[_reg15] = new Array(_reg12);
            _reg6 = 0;
        L_00425:
            if ((_reg6 < _reg12)) {
                _reg7[_reg15][_reg6] = new Array(0, 0, 0);
                _reg6 = (_reg6 + 1);
                goto L_00425;
            }
            _reg15 = (_reg15 + 1);
            goto L_00376;
        }
        this.spawnPoints = new Array();
        this.crateSpawnPoints = new Array();
        this.grounds = new Array();
        _reg4 = 0;
    L_00597:
        if ((_reg4 < _reg12)) {
            _reg3 = 0;
        L_00628:
            if ((_reg3 < _reg16)) {
                _reg19 = (_reg19 + 1);
                _reg2 = Number(_reg18[_reg19]);
                _reg5 = false;
                _reg9 = false;
                _reg8 = false;
                if (((_reg2 / 4) >= 1)) {
                    _reg9 = true;
                    _reg2 = (_reg2 % 4);
                }
                if (((_reg2 / 2) >= 1)) {
                    _reg8 = true;
                    _reg2 = (_reg2 % 2);
                }
                if ((_reg2 >= 1)) {
                    _reg5 = true;
                }
                if (_reg5) {
                    _reg7[_reg3][_reg4][0] = 1;
                }
                if (_reg8) {
                    _reg7[_reg3][(_reg4 - 1)][1] = 1;
                }
                if (_reg9) {
                    _reg7[_reg3][_reg4][2] = 1;
                }
                if (_reg5) {
                    this.grounds.push({x: _reg3, y: _reg4});
                }
                _reg3 = (_reg3 + 1);
                goto L_00628;
            }
            _reg4 = (_reg4 + 1);
            goto L_00597;
        }
        _reg10 = (_reg10 + 1);
        _reg24 = Number(_reg11[_reg10]);
        _reg10 = (_reg10 + 1);
        _reg23 = Number(_reg11[_reg10]);
        _reg15 = 0;
    L_01096:
        if ((_reg15 < _reg23)) {
            _reg10 = (_reg10 + 1);
            _reg13 = Number(_reg11[_reg10]);
            _reg10 = (_reg10 + 1);
            _reg14 = Number(_reg11[_reg10]);
            _reg10 = (_reg10 + 1);
            _reg17 = Number(_reg11[_reg10]);
            _reg10 = (_reg10 + 1);
            _reg20 = _reg11[_reg10].split(",");
            _reg0 = _reg17;
            if ((_reg0 !== 5)) {
                if ((_reg0 === 8)) goto L_01314;
            } else {
                this.spawnPoints.push({x: (_reg13 - 1), y: (_reg14 - 1)});
                goto L_01374;
                this.crateSpawnPoints.push({x: (_reg13 - 1), y: (_reg14 - 1)});
            }
            _reg15 = (_reg15 + 1);
            goto L_01096;
        }
        _reg10 = (_reg10 + 1);
        this.playCount = (this.playCount + 1);
        this.title = this.data[this.selectedMaze].t;
        this.creator = this.data[this.selectedMaze].n;
        return _reg7;
    };
    _reg2.getSpawnPoints = function() {
        return this.spawnPoints.concat();
    };
    _reg2.getCrateSpawnPoints = function() {
        return this.crateSpawnPoints.concat();
    };
    _reg2.getGrounds = function() {
        return this.grounds.concat();
    };
    _reg2.getPlayCount = function() {
        return this.playCount;
    };
    _reg2.getTitle = function() {
        return this.title;
    };
    _reg2.getCreator = function() {
        return this.creator;
    };
    _reg2.finishWithMaze = function() {
        this.sendRequest(this.selectedMaze);
        this.playCount = 0;
    };
    _reg2.sendRequest = function(num) {
        _reg3 = undefined;
        if (((this.userCount == 0) && (this.usernames.length == 0))) {
            _reg3 = ("c=" + Math.random());
        } else {
            _reg3 = ("userName=" + this.usernames[Math.floor((Math.random() * this.userCount))]);
        }
        _reg3 = ("http://www.pixvi.net/includes/loadMaze.php?q=" + Base64.Encode(_root.shuffleMessage(((((_reg3 + "&a=") + Math.random()) + "&b=") + Math.random()))));
        this.data[num] = undefined;
    };
    _reg1.BUFFER_SIZE = 2;
    _reg1.NUM_PLAYS = 3;
    /* expr */ ASSetPropFlags(_global.MazeDataFetcher.prototype, null, 1);
}
