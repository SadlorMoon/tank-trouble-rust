display.text = "";
timer = 0;
knock = 0;
somebodyIsThere = false;
onEnterFrame = function()
{
   if(timer++ > 15)
   {
      timer = 0;
      display.text = "";
      if(somebodyIsThere)
      {
         display.text = "Who\'s\nthere?\n";
         if(knock == 0)
         {
            somebodyIsThere = false;
         }
      }
      knock = Math.max(0,knock - 1);
   }
};
onMouseDown = function()
{
   if(!somebodyIsThere)
   {
      knock++;
      if(knock == 2)
      {
         somebodyIsThere = true;
      }
      timer = 0;
      display.text += "*KNOCK*\n";
   }
};
