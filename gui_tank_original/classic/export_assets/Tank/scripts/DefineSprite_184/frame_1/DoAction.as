function reset()
{
   i = 0;
   while(i < 7)
   {
      ii = 0;
      while(ii < 4)
      {
         t = eval("t" + i + ii);
         t._x = ii * 8;
         t._visible = true;
         ii++;
      }
      i++;
   }
}
reset();
scramble = true;
timer = 90;
onEnterFrame = function()
{
   if(timer-- <= 0)
   {
      if(scramble)
      {
         reset();
         timer = Math.random() * 60;
      }
      else
      {
         timer = Math.random() * 30;
      }
      scramble = !scramble;
   }
   if(delay-- <= 0 && scramble)
   {
      delay = 2;
      i = 0;
      while(i < 7)
      {
         if(Math.random() > 0.9)
         {
            d = 8 - 16 * int(Math.random() * 2);
            ii = 0;
            while(ii < 4)
            {
               t = eval("t" + i + ii);
               t._x += d;
               ii++;
            }
         }
         else
         {
            ii = 0;
            while(ii < 4)
            {
               t = eval("t" + i + ii);
               t._x = 8 * ii;
               ii++;
            }
         }
         i++;
      }
      i = 0;
      while(i < 7)
      {
         ii = 0;
         while(ii < 4)
         {
            t = eval("t" + i + ii);
            if(Math.random() > 0.95)
            {
               t._visible = false;
            }
            else
            {
               t._visible = true;
            }
            ii++;
         }
         i++;
      }
   }
};
