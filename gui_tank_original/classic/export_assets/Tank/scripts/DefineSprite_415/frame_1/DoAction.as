code.text = "";
t = "        \n        \n        \n        \n        ";
onEnterFrame = function()
{
   if(delay-- <= 0)
   {
      delay = 5;
      t = t.substr(9);
      t += "\n";
      i = 0;
      while(i < 8)
      {
         if(Math.random() > 0.9)
         {
            t += "↑";
         }
         else
         {
            t += " ";
         }
         i++;
      }
      code.text = t;
   }
};
