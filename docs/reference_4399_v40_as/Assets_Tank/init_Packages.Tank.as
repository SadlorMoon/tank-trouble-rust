// Source: 4399_Assets_Tank.swf | DoInitAction for __Packages.Tank (cid=309)

// --- DoInitAction #1 ---
if (!(_global.Tank)) {
    _reg1 = function() {
        super();
        this.turretColor = new Color(this.turret.background);
        this.tracksColor = new Color(this.tracks.background);
        this.setup(16777215, 16777215, 0, 0, 0, 0, 0, 0, 0);
    };
    _global.Tank = _reg1;
    /* extends */ _global.Tank.prototype = new MovieClip();
    _reg2 = _reg1.prototype;
    _reg2.setTurretColor = function(color) {
        this.turretColor.setRGB(color);
    };
    _reg2.setTracksColor = function(color) {
        this.tracksColor.setRGB(color);
    };
    _reg2.setTurret = function(turret) {
        _reg2 = this.turretColor.getRGB();
        this.turret.gotoAndStop((turret + 1));
        this.setTurretColor(_reg2);
    };
    _reg2.setTracks = function(tracks) {
        _reg2 = this.tracksColor.getRGB();
        this.tracks.gotoAndStop((tracks + 1));
        this.setTracksColor(_reg2);
    };
    _reg2.setTurretAccessory = function(accessory) {
        if ((accessory == 0)) {
            this.turretAccessory._visible = false;
        } else {
            this.turretAccessory._visible = true;
            this.turretAccessory.gotoAndStop(accessory);
            this.turretAccessory.background._visible = false;
        }
    };
    _reg2.setBarrelAccessory = function(accessory) {
        if ((accessory == 0)) {
            this.barrelAccessory._visible = false;
        } else {
            this.barrelAccessory._visible = true;
            this.barrelAccessory.gotoAndStop(accessory);
            this.barrelAccessory.background._visible = false;
        }
    };
    _reg2.setFrontAccessory = function(accessory) {
        if ((accessory == 0)) {
            this.frontAccessory._visible = false;
        } else {
            this.frontAccessory._visible = true;
            this.frontAccessory.gotoAndStop(accessory);
            this.frontAccessory.background._visible = false;
        }
    };
    _reg2.setBackAccessory = function(accessory) {
        if ((accessory == 0)) {
            this.backAccessory._visible = false;
        } else {
            this.backAccessory._visible = true;
            this.backAccessory.gotoAndStop(accessory);
            this.backAccessory.background._visible = false;
        }
    };
    _reg2.setBadge = function(badge) {
        if ((badge == 0)) {
            this.badge._visible = false;
        } else {
            this.badge._visible = true;
            this.badge.gotoAndStop(badge);
        }
    };
    _reg2.setup = function(turretColor, tracksColor, turret, tracks, turretAccessory, barrelAccessory, frontAccessory, backAccessory, badge) {
        this.setTurretColor(turretColor);
        this.setTracksColor(tracksColor);
        this.setTurret(turret);
        this.setTracks(tracks);
        this.setTurretAccessory(turretAccessory);
        this.setBarrelAccessory(barrelAccessory);
        this.setFrontAccessory(frontAccessory);
        this.setBackAccessory(backAccessory);
        this.setBadge(badge);
    };
    /* expr */ ASSetPropFlags(_global.Tank.prototype, null, 1);
}
