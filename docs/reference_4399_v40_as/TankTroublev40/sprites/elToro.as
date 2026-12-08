// Source: 4399_TankTroublev40.swf | DefineSprite 'elToro' (cid=202, frames=1)

// --- Frame 1 ---
function trail(angle) {
    _reg6 = _root.game.getNextHighestDepth();
    s = _root.game.createEmptyMovieClip(("elToroTrail-" + _reg6), _root.game.getNextHighestDepth());
    owner.swapDepths(s);
    s.beginFill(myColor, 100);
    _reg4 = {x: (elToroPositionA.x - (((Math.cos(angle) * _root.SCALE) * 5.5) / 16)), y: (elToroPositionA.y - (((Math.sin(angle) * _root.SCALE) * 5.5) / 16))};
    _reg3 = {x: (elToroPositionB.x - (((Math.cos(angle) * _root.SCALE) * 5.5) / 16)), y: (elToroPositionB.y - (((Math.sin(angle) * _root.SCALE) * 5.5) / 16))};
    s.moveTo(oldTrailPosA.x, oldTrailPosA.y);
    s.lineTo(_reg4.x, _reg4.y);
    s.lineTo(_reg3.x, _reg3.y);
    s.lineTo(oldTrailPosB.x, oldTrailPosB.y);
    s.lineTo(oldTrailPosA.x, oldTrailPosA.y);
    s.endFill();
    oldTrailPosA = _reg4;
    oldTrailPosB = _reg3;
    s._alpha = 80;
    s.onEnterFrame = function() {
        if (_root.frozen) {
            return;
        }
        this._alpha = (this._alpha - 20);
        if ((this._alpha <= 0)) {
            this.removeMovieClip();
        }
    };
}
function snort(angle) {
    _reg6 = 0;
L_00017:
    if ((_reg6 < _root.ELTORONUMBEROFSNORTS)) {
        _reg4 = (Math.random() > 0.5);
        _reg7 = _root.game.getNextHighestDepth();
        s = _root.game.createEmptyMovieClip(("elToroSnort-" + _reg7), _root.game.getNextHighestDepth());
        owner.swapDepths(s);
        s.lineStyle((4 * (_root.SCALE / 50)), (Math.round((random(4) + 6)) * 1118481), 20);
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        if (_reg4) {
            s.xspeed = (((Math.sin((angle + 0.9)) * 5) + (2 * (Math.random() - 0.5))) * (_root.SCALE / 50));
            s.yspeed = ((((0 - Math.cos((angle + 0.9))) * 5) + (2 * (Math.random() - 0.5))) * (_root.SCALE / 50));
        } else {
            s.xspeed = ((((0 - Math.sin((angle - 0.9))) * 5) + (2 * (Math.random() - 0.5))) * (_root.SCALE / 50));
            s.yspeed = (((Math.cos((angle - 0.9)) * 5) + (2 * (Math.random() - 0.5))) * (_root.SCALE / 50));
        }
        _reg5 = Math.sqrt(((xSpeed * xSpeed) + (ySpeed * ySpeed)));
        if (isNaN(_reg5)) {
            _reg5 = 1;
        }
        if (_reg4) {
            s.x = (elToroPosition.x + (((((0 - Math.cos(angle)) + Math.sin(angle)) * _root.SCALE) * 1) / 16));
            s.y = (elToroPosition.y + (((((0 - Math.sin(angle)) - Math.cos(angle)) * _root.SCALE) * 1) / 16));
        } else {
            s.x = (elToroPosition.x + (((((0 - Math.cos(angle)) - Math.sin(angle)) * _root.SCALE) * 1) / 16));
            s.y = (elToroPosition.y + (((((0 - Math.sin(angle)) + Math.cos(angle)) * _root.SCALE) * 1) / 16));
        }
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 5);
            this._yscale = (this._yscale + 5);
            this._alpha = (this._alpha - (10 - (Math.random() * 10)));
            this.xspeed = (this.xspeed * 0.85);
            this.yspeed = (this.yspeed * 0.85);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg6 = (_reg6 + 1);
        goto L_00017;
    }
}
function impact(x, y, speedX, speedY) {
    if (_root.soundOn) {
        _root[("soundBounce" + random(2))].start();
    }
    hitCount = (hitCount + 1);
    _reg3 = 0;
L_00072:
    if ((_reg3 < 10)) {
        p = _root.game.createEmptyMovieClip(("particle-" + _root.game.getNextHighestDepth()), _root.game.getNextHighestDepth());
        _reg4 = (Math.random() * 360);
        _reg5 = ((0.5 + Math.random()) * (_root.SCALE / 50));
        p.lineStyle(((Math.random() * 2) * (_root.SCALE / 50)), myColor);
        p.moveTo(0, 0);
        p.lineTo(1, 0);
        p.xspeed = ((Math.cos(_reg4) * _reg5) + (2 * speedX));
        p.yspeed = ((Math.sin(_reg4) * _reg5) + (2 * speedY));
        p.x = (x + p.xspeed);
        p.y = (y + p.yspeed);
        p._x = p.x;
        p._y = p.y;
        p.lifetime = 12;
        p.alpha = 100;
        p.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            this._alpha = this.alpha;
            this.xspeed = (this.xspeed * 0.95);
            this.yspeed = (this.yspeed * 0.95);
            this.lifetime = (this.lifetime - 1);
            if ((this.lifetime <= 0)) {
                this.alpha = (this.alpha - 5);
            }
            if ((this.alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg3 = (_reg3 + 1);
        goto L_00072;
    }
}
function repulseBullet(bullet) {
    _reg7 = _root.squaredDistanceToLine(elToroPositionA, elToroPositionB, bullet);
    if ((_reg7 < (_root.ELTOROSIZE * _root.ELTOROSIZE))) {
        _reg5 = {x: (elToroPosition.x - bullet.x), y: (elToroPosition.y - bullet.y)};
        _reg8 = ((_reg5.x * bullet.xSpeed) + (_reg5.y * bullet.ySpeed));
        if ((_reg8 > 0)) {
            bullet.xSpeed = (0 - bullet.xSpeed);
            bullet.ySpeed = (0 - bullet.ySpeed);
            _reg3 = {x: Math.sin((((owner._rotation - 90) * 3.141593) / 180)), y: (0 - Math.cos((((owner._rotation - 90) * 3.141593) / 180)))};
            _reg6 = ((_reg3.x * _reg3.x) + (_reg3.y * _reg3.y));
            _reg4 = (((bullet.xSpeed * _reg3.x) + (bullet.ySpeed * _reg3.y)) / _reg6);
            bullet.xSpeed = (bullet.xSpeed - ((2 * _reg3.x) * _reg4));
            bullet.ySpeed = (bullet.ySpeed - ((2 * _reg3.y) * _reg4));
            impact(elToroPosition.x, elToroPosition.y, bullet.xSpeed, bullet.ySpeed);
        }
    }
}
var elToroPosition;
var elToroPositionA;
var elToroPositionB;
var hitCount = 0;
var oldForwardSpeed = owner.forwardSpeed;
var oldTrailPosA;
var oldTrailPosB;
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    if (!(owner.alive)) {
        owner.equipment = undefined;
        owner.currentEquipment = "";
        this.removeMovieClip();
    }
    if ((hitCount >= 5)) {
        owner.equipment = undefined;
        owner.currentEquipment = "";
        owner.elToroReady = true;
        owner.forwardSpeed = oldForwardSpeed;
        _root.setWeapon(owner, "bullet");
        this.removeMovieClip();
    }
    _reg3 = (((owner._rotation - 90) * 3.141593) / 180);
    elToroPosition = {x: (owner._x + (((Math.cos(_reg3) * _root.SCALE) * 4.5) / 16)), y: (owner._y + (((Math.sin(_reg3) * _root.SCALE) * 4.5) / 16))};
    elToroPositionA = {x: (elToroPosition.x + (((Math.sin(_reg3) * _root.SCALE) * 3) / 16)), y: (elToroPosition.y - (((Math.cos(_reg3) * _root.SCALE) * 3) / 16))};
    elToroPositionB = {x: (elToroPosition.x - (((Math.sin(_reg3) * _root.SCALE) * 3) / 16)), y: (elToroPosition.y + (((Math.cos(_reg3) * _root.SCALE) * 3) / 16))};
    if (charging) {
        if ((chargeCounter > 0)) {
            chargeCounter = (chargeCounter - 1);
        }
        if ((chargeCounter > (_root.ELTOROCHARGETIME - _root.ELTOROSNORTTIME))) {
            snort(_reg3);
        }
        if ((chargeCounter == 0)) {
            charging = false;
            running = true;
            owner.forwardSpeed = (8 * (_root.SCALE / 50));
            oldTrailPosA = {x: (elToroPositionA.x - (((Math.cos(_reg3) * _root.SCALE) * 5.5) / 16)), y: (elToroPositionA.y - (((Math.sin(_reg3) * _root.SCALE) * 5.5) / 16))};
            oldTrailPosB = {x: (elToroPositionB.x - (((Math.cos(_reg3) * _root.SCALE) * 5.5) / 16)), y: (elToroPositionB.y - (((Math.sin(_reg3) * _root.SCALE) * 5.5) / 16))};
        }
    }
    if (running) {
        if (!(owner.attemptToMove(true, false, false, false))) {
            if (_root.soundOn) {
                _root.soundExplosion3.start();
            }
            runCounter = 1;
            _root.shake = Math.max(_root.MAXSHAKE, (_root.shake + 7));
        }
        trail(_reg3);
        if ((runCounter > 0)) {
            runCounter = (runCounter - 1);
        }
        if ((runCounter == 0)) {
            owner.equipment = undefined;
            owner.currentEquipment = "";
            owner.elToroReady = true;
            owner.forwardSpeed = oldForwardSpeed;
            _root.setWeapon(owner, "bullet");
            this.removeMovieClip();
        }
    }
};
