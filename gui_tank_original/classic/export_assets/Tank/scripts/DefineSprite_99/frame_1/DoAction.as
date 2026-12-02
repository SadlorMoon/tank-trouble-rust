line1 = "";
line2 = "";
line3 = "";
display.text = "";
roll = false;
timer = 0;
timeOut = 0;
delay = 0;
onEnterFrame = function()
{
   if(roll && timeOut-- <= 0)
   {
      if(delay < 8)
      {
         timeOut = delay;
         delay *= 1.05;
         d1 = int(Math.random() * 6) + 1;
         Math.random();
         d2 = int(Math.random() * 6) + 1;
         line1 = "";
         line2 = "";
         line3 = "";
         diceMe(d1);
         line1 += "  ";
         line2 += "  ";
         line3 += "  ";
         diceMe(d2);
      }
      else if(timer++ > 30 && timer < 150 && (d1 == 6 && d1 == d2))
      {
         line1 = "/?lucky_";
         line2 = "roller";
         line3 = "";
      }
      else if(timer > 150 || timer > 30 && !(d1 == 6 && d1 == d2))
      {
         line1 = "";
         line2 = "";
         line3 = "";
         roll = false;
      }
      display.text = line1 + "\n" + line2 + "\n" + line3;
   }
};
onMouseDown = function()
{
   if(!roll)
   {
      delay = 1;
      timeOut = 0;
      timer = 0;
      roll = true;
   }
};
diceMe = function(t)
{
   switch(t)
   {
      case 1:
         line1 += "   ";
         line2 += " · ";
         line3 += "   ";
         break;
      case 2:
         line1 += "·  ";
         line2 += "   ";
         line3 += "  ·";
         break;
      case 3:
         line1 += "  ·";
         line2 += " · ";
         line3 += "·  ";
         break;
      case 4:
         line1 += "· ·";
         line2 += "   ";
         line3 += "· ·";
         break;
      case 5:
         line1 += "· ·";
         line2 += " · ";
         line3 += "· ·";
         break;
      case 6:
         line1 += "· ·";
         line2 += "· ·";
         line3 += "· ·";
      default:
         return;
   }
};
