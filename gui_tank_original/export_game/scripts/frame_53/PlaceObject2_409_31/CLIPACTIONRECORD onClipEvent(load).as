onClipEvent(load){
   if(!OTHER_HOST)
   {
      this._visible = false;
   }
   else
   {
      switch(random(4))
      {
         case 0:
            this.linkText.text = "Customize your tank at www.TankTrouble.com";
            break;
         case 1:
            this.linkText.text = "Battle online at www.TankTrouble.com";
            break;
         case 2:
            this.linkText.text = "Get achievements at www.TankTrouble.com";
            break;
         case 3:
            this.linkText.text = "Collect cool tankcessories at www.TankTrouble.com";
      }
   }
}
