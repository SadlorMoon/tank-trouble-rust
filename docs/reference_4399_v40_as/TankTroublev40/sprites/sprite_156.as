// Source: 4399_TankTroublev40.swf | DefineSprite 'sprite_156' (cid=156, frames=4)

// --- Frame 2 ---
var j = 0;
L_00240:
if ((j < 20)) {
    s = _root.createEmptyMovieClip(("smoke-2-" + j), _root.getNextHighestDepth());
    s.lineStyle(12, (Math.round(random(4)) * 2236962), (20 + random(10)));
    s.moveTo(0, 0);
    s.lineTo(0, 1);
    s.xspeed = (((Math.random() * 2) - 1) * 1);
    s.yspeed = (((Math.random() * 2) - 1) * 1);
    var point = new flash.geom.Point(20, -20);
    this.localToGlobal(point);
    s.x = ((point.x + (s.xspeed * (random(6) + 2))) + (random(2) - 1));
    s.y = ((point.y + (s.yspeed * (random(6) + 2))) + (random(2) - 1));
    s._x = s.x;
    s._y = s.y;
    s.onEnterFrame = function() {
        this._xscale = (this._xscale + 3);
        this._yscale = (this._yscale + 3);
        this._alpha = (this._alpha - (4 + (Math.random() * 3)));
        this.xspeed = (this.xspeed * 0.93);
        this.yspeed = (this.yspeed * 0.93);
        this.x = (this.x + this.xspeed);
        this.y = (this.y + this.yspeed);
        this._x = this.x;
        this._y = this.y;
        if ((this._alpha <= 0)) {
            this.removeMovieClip();
        }
    };
    j = (j + 1);
    goto L_00240;
}

// --- Frame 3 ---
var j = 0;
L_00240:
if ((j < 20)) {
    s = _root.createEmptyMovieClip(("smoke-2-" + j), _root.getNextHighestDepth());
    s.lineStyle(12, (Math.round(random(4)) * 2236962), (20 + random(10)));
    s.moveTo(0, 0);
    s.lineTo(0, 1);
    s.xspeed = (((Math.random() * 2) - 1) * 1);
    s.yspeed = (((Math.random() * 2) - 1) * 1);
    var point = new flash.geom.Point(42, -13);
    this.localToGlobal(point);
    s.x = ((point.x + (s.xspeed * (random(6) + 2))) + (random(2) - 1));
    s.y = ((point.y + (s.yspeed * (random(6) + 2))) + (random(2) - 1));
    s._x = s.x;
    s._y = s.y;
    s.onEnterFrame = function() {
        this._xscale = (this._xscale + 3);
        this._yscale = (this._yscale + 3);
        this._alpha = (this._alpha - (4 + (Math.random() * 3)));
        this.xspeed = (this.xspeed * 0.93);
        this.yspeed = (this.yspeed * 0.93);
        this.x = (this.x + this.xspeed);
        this.y = (this.y + this.yspeed);
        this._x = this.x;
        this._y = this.y;
        if ((this._alpha <= 0)) {
            this.removeMovieClip();
        }
    };
    j = (j + 1);
    goto L_00240;
}

// --- Frame 4 ---
stop();
var j = 0;
L_00241:
if ((j < 20)) {
    s = _root.createEmptyMovieClip(("smoke-2-" + j), _root.getNextHighestDepth());
    s.lineStyle(12, (Math.round(random(4)) * 2236962), (20 + random(10)));
    s.moveTo(0, 0);
    s.lineTo(0, 1);
    s.xspeed = (((Math.random() * 2) - 1) * 1);
    s.yspeed = (((Math.random() * 2) - 1) * 1);
    var point = new flash.geom.Point(70, -3);
    this.localToGlobal(point);
    s.x = ((point.x + (s.xspeed * (random(6) + 2))) + (random(2) - 1));
    s.y = ((point.y + (s.yspeed * (random(6) + 2))) + (random(2) - 1));
    s._x = s.x;
    s._y = s.y;
    s.onEnterFrame = function() {
        this._xscale = (this._xscale + 3);
        this._yscale = (this._yscale + 3);
        this._alpha = (this._alpha - (4 + (Math.random() * 3)));
        this.xspeed = (this.xspeed * 0.93);
        this.yspeed = (this.yspeed * 0.93);
        this.x = (this.x + this.xspeed);
        this.y = (this.y + this.yspeed);
        this._x = this.x;
        this._y = this.y;
        if ((this._alpha <= 0)) {
            this.removeMovieClip();
        }
    };
    j = (j + 1);
    goto L_00241;
}
