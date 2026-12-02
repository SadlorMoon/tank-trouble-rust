display.text = "";
secretMessage = "        ○ ○ ○ I♥ DONUTS ○ ○ ○";
i = 0;
onEnterFrame = function()
{
   if(delay-- <= 0)
   {
      delay = 5;
      display.text = secretMessage.substr(i++,8);
      if(i > secretMessage.length)
      {
         i = 0;
      }
   }
};
