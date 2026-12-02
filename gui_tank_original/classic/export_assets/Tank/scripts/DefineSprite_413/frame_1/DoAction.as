code.text = "";
t = "        \n        \n        \n        \n        ";
onEnterFrame = function()
{
   if(delay-- <= 0)
   {
      delay = 5;
      t = t.substr(9);
      i = 0;
      while(i < t.length)
      {
         if(!(i == 8 || i == 17 || i == 26 || i == 35))
         {
            if(Math.random() > 0.7)
            {
               t = t.substr(0,i) + " " + t.substr(i + 1);
            }
         }
         i++;
      }
      t += "\n♥♥♥♥♥♥♥♥";
      code.text = t;
   }
};
