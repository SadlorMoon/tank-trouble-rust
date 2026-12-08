// Source: 4399_TankTroublev40.swf | DefineSprite 'sprite_166' (cid=166, frames=1)

// --- Frame 1 ---
function add(amount) {
    _reg5 = Number(score.text);
    score.text = (_reg5 + amount);
    _reg4 = 0;
L_00052:
    if ((_reg4 < _root.NUMBEROFFRAGMENTS)) {
        f = _root.createEmptyMovieClip(((("fragment" + number) + "-") + _reg4), _root.getNextHighestDepth());
        dir = (0.785398 + ((Math.random() * 3.141593) * 0.5));
        speed = ((Math.random() * 3) + 1.5);
        f.xspeed = (Math.cos(dir) * (speed / 1.5));
        f.yspeed = ((0 - Math.sin(dir)) * (speed / 1.5));
        f.rotspeed = ((Math.random() * 120) - 60);
        f.active = true;
        f.smokenamebase = ((("smoke-fragment" + number) + "-") + _reg4);
        f.smokecounter = 0;
        f.hitPoints = new Array();
        f.lineStyle(2, 3618615, 100, false, "none");
        point1 = {x: (random(10) - 5), y: (random(10) - 5)};
        point2 = {x: (random(10) - 5), y: (random(10) - 5)};
        center = {x: ((point1.x + point2.x) / 2), y: ((point1.y + point2.y) / 2)};
        f.moveTo((point1.x - center.x), (point1.y - center.y));
        f.lineTo((point2.x - center.x), (point2.y - center.y));
        f.hitPoints.push({x: (point2.x - center.x), y: (point2.y - center.y)});
        f.hitPoints.push({x: (point1.x - center.x), y: (point1.y - center.y)});
        f.spawnCounter = 0;
        f.x = ((this._x + score._x) + (score._width * Math.random()));
        f.y = ((this._y + score._y) + ((score._height * Math.random()) * 0.5));
        f._x = f.x;
        f._y = f.y;
        f._rotation = random(360);
        f.onEnterFrame = function() {
            if (this.active) {
                this.x = (this.x + this.xspeed);
                this.y = (this.y + this.yspeed);
                this._x = this.x;
                this._y = this.y;
                this.xspeed = (this.xspeed * 0.97);
                this.yspeed = (this.yspeed + 0.2);
                this.rotspeed = (this.rotspeed * 0.99);
                this._rotation = (this._rotation + this.rotspeed);
                if (this.hitCheck(this.hitPoints)) {
                    this.active = false;
                }
            }
            if ((!(this.active) || ((Math.abs(this.xspeed) < 0.5) && (Math.abs(this.yspeed) < 0.5)))) {
                this._alpha = (this._alpha - 5);
            }
            if ((this._alpha <= 0)) {
                this.active = false;
                this.removeMovieClip();
            }
        };
        f.hitCheck = function(points) {
            _reg3 = 0;
        L_00017:
            if ((_reg3 < points.length)) {
                point = {x: points[_reg3].x, y: points[_reg3].y};
                this.localToGlobal(point);
                if ((((_root.MOVIEHEIGHT - 25) + 13) < point.y)) {
                    return true;
                }
                _reg3 = (_reg3 + 1);
                goto L_00017;
            }
            return false;
        };
        _reg4 = (_reg4 + 1);
        goto L_00052;
    }
    _reg4 = 0;
L_01902:
    if ((_reg4 < (_root.NUMBEROFSMOKECLOUDS * 4))) {
        _root.createEmptyMovieClip(((("smoke" + number) + "-") + _reg4), _root.getNextHighestDepth());
        s = _root[((("smoke" + number) + "-") + _reg4)];
        s.lineStyle(8, (Math.round((random(4) + 4)) * 1118481), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = ((Math.random() * 1.5) - 0.75);
        s.yspeed = ((Math.random() * 1) - 2.5);
        s.x = ((this._x + score._x) + (score._width * Math.random()));
        s.y = ((this._y + score._y) + ((score._height * Math.random()) * 0.75));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (5 - (Math.random() * 3)));
            this.xspeed = (this.xspeed * 0.93);
            this.yspeed = (this.yspeed * 0.95);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg4 = (_reg4 + 1);
        goto L_01902;
    }
}
function subtract(amount) {
    _reg1 = Number(score.text);
    score.text = (_reg1 - amount);
}
