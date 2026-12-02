class Tank extends MovieClip
{
   var backAccessory;
   var badge;
   var barrelAccessory;
   var frontAccessory;
   var tracks;
   var tracksColor;
   var turret;
   var turretAccessory;
   var turretColor;
   function Tank()
   {
      super();
      this.turretColor = new Color(this.turret.background);
      this.tracksColor = new Color(this.tracks.background);
      this.setup(16777215,16777215,0,0,0,0,0,0,0);
   }
   function setTurretColor(color)
   {
      this.turretColor.setRGB(color);
   }
   function setTracksColor(color)
   {
      this.tracksColor.setRGB(color);
   }
   function setTurret(turret)
   {
      var _loc2_ = this.turretColor.getRGB();
      this.turret.gotoAndStop(turret + 1);
      this.setTurretColor(_loc2_);
   }
   function setTracks(tracks)
   {
      var _loc2_ = this.tracksColor.getRGB();
      this.tracks.gotoAndStop(tracks + 1);
      this.setTracksColor(_loc2_);
   }
   function setTurretAccessory(accessory)
   {
      if(accessory == 0)
      {
         this.turretAccessory._visible = false;
      }
      else
      {
         this.turretAccessory._visible = true;
         this.turretAccessory.gotoAndStop(accessory);
         this.turretAccessory.background._visible = false;
      }
   }
   function setBarrelAccessory(accessory)
   {
      if(accessory == 0)
      {
         this.barrelAccessory._visible = false;
      }
      else
      {
         this.barrelAccessory._visible = true;
         this.barrelAccessory.gotoAndStop(accessory);
         this.barrelAccessory.background._visible = false;
      }
   }
   function setFrontAccessory(accessory)
   {
      if(accessory == 0)
      {
         this.frontAccessory._visible = false;
      }
      else
      {
         this.frontAccessory._visible = true;
         this.frontAccessory.gotoAndStop(accessory);
         this.frontAccessory.background._visible = false;
      }
   }
   function setBackAccessory(accessory)
   {
      if(accessory == 0)
      {
         this.backAccessory._visible = false;
      }
      else
      {
         this.backAccessory._visible = true;
         this.backAccessory.gotoAndStop(accessory);
         this.backAccessory.background._visible = false;
      }
   }
   function setBadge(badge)
   {
      if(badge == 0)
      {
         this.badge._visible = false;
      }
      else
      {
         this.badge._visible = true;
         this.badge.gotoAndStop(badge);
      }
   }
   function setup(turretColor, tracksColor, turret, tracks, turretAccessory, barrelAccessory, frontAccessory, backAccessory, badge)
   {
      this.setTurretColor(turretColor);
      this.setTracksColor(tracksColor);
      this.setTurret(turret);
      this.setTracks(tracks);
      this.setTurretAccessory(turretAccessory);
      this.setBarrelAccessory(barrelAccessory);
      this.setFrontAccessory(frontAccessory);
      this.setBackAccessory(backAccessory);
      this.setBadge(badge);
   }
}
