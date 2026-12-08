// Source: 4399_TankTroublev40.swf | DefineSprite 'fragbomb' (cid=217, frames=1)

// --- Frame 1 ---
function hitCheck(mc, point) {
    localToGlobal(point);
    if (mc.hitTest(point.x, point.y, true)) {
        return true;
    }
    return false;
}
function detonate() {
    if (_root.soundOn) {
        _root.soundExplosion3.start();
        _root.soundExplosion3.start();
        _root.soundExplosion3.start();
    }
    _root.shake = Math.max(_root.MAXSHAKE, (_root.shake + 7));
    owner.fragFired = false;
    owner.lastFrag = undefined;
    _root.setWeapon(owner, "bullet");
    if ((level > 0)) {
        _reg5 = 0;
    L_00224:
        if ((_reg5 < _root.FRAGFRAGMENTS)) {
            fragDepth = _root.game.getNextHighestDepth();
            fragName = ("fragfragment" + fragDepth);
            frag = _root.game.attachMovie("fragbombfragment", fragName, fragDepth);
            this.swapDepths(frag);
            frag.x = _x;
            frag.y = _y;
            frag._x = frag.x;
            frag._y = frag.y;
            frag._xscale = (170 * (_root.SCALE / 50));
            frag._yscale = (170 * (_root.SCALE / 50));
            frag._rotation = random(360);
            _reg6 = (25 + random(25));
            frag.rotSpeed = ((Math.random() <= 0.5) ? (0 - _reg6) : _reg6);
            _reg4 = random(360);
            frag.xSpeed = (((Math.cos((((_reg4 - 90) * 3.141593) / 180)) * ((_root.FRAGSPEED - (Math.random() * _root.FRAGSPEED)) + 4)) / _root.FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
            frag.ySpeed = (((Math.sin((((_reg4 - 90) * 3.141593) / 180)) * ((_root.FRAGSPEED - (Math.random() * _root.FRAGSPEED)) + 4)) / _root.FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
            frag.active = true;
            frag.owner = owner;
            _reg5 = (_reg5 + 1);
            goto L_00224;
        }
    }
    _reg3 = 0;
L_00942:
    if ((_reg3 < _root.FRAGSMOKECLOUDS)) {
        s = _root.game.createEmptyMovieClip(((("smokefrag" + owner) + "-") + _reg3), _root.game.getNextHighestDepth());
        s.lineStyle(((15 * (_root.SCALE / 50)) * ((level + 2) / (_root.FRAGLEVELS + 2))), (Math.round(random(4)) * 1118481), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_x + (s.xspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s.y = ((_y + (s.yspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (3 - (Math.random() * 2)));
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
        _reg3 = (_reg3 + 1);
        goto L_00942;
    }
    this.removeMovieClip();
}
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (!(owner.alive)) {
        detonate();
    }
    i = 0;
L_00069:
    if ((i < _root.FRAGHITCHECKINTERVALS)) {
        previousX = x;
        previousY = y;
        x = (x + xSpeed);
        y = (y + ySpeed);
        _x = x;
        _y = y;
        if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
            if (_root.soundOn) {
                _root[("soundBounce" + random(2))].start();
            }
            x = previousX;
            y = previousY;
            x = (x - xSpeed);
            y = (y + ySpeed);
            _x = x;
            _y = y;
            if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                hitOnXInvert = true;
            } else {
                hitOnXInvert = false;
            }
            x = previousX;
            y = previousY;
            x = (x + xSpeed);
            y = (y - ySpeed);
            _x = x;
            _y = y;
            if (hitCheck(_root.game.mazemc, {x: 0, y: 0})) {
                hitOnYInvert = true;
            } else {
                hitOnYInvert = false;
            }
            if ((hitOnXInvert && !(hitOnYInvert))) {
                ySpeed = (0 - ySpeed);
            } else {
                if ((hitOnYInvert && !(hitOnXInvert))) {
                    xSpeed = (0 - xSpeed);
                } else {
                    xSpeed = (0 - xSpeed);
                    ySpeed = (0 - ySpeed);
                }
            }
            x = previousX;
            y = previousY;
            x = (x + xSpeed);
            y = (y + ySpeed);
        }
        i = (i + 1);
        goto L_00069;
    }
    _x = x;
    _y = y;
    if ((deadly == 0)) {
        var i = 0;
    L_00870:
        if ((i < _root.TANKS)) {
            if ((_root.game[("tank" + i)].alive && hitCheck(_root.game[("tank" + i)], {x: 0, y: 0}))) {
                _root.registerHit(owner, _root.game[("tank" + i)]);
                _root.destroyTank(i);
                detonate();
            }
            i = (i + 1);
            goto L_00870;
        }
    }
    if ((deadly > 0)) {
        deadly = (deadly - 1);
    }
    lifetime = (lifetime - 1);
    if ((lifetime <= 0)) {
        detonate();
        this.removeMovieClip();
    }
};
