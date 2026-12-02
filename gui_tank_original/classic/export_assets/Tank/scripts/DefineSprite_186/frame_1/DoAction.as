code.text = "";
choresArray = ["Make\nScrap-\nyard    ","Catch\nlabrats ","Eat\ndonuts","Install\nsecret\nbackdoor","Feed\nLaika   ","Backup\nsource-\ncode    "];
checksArray = ["\n","\n","○○\n","\n","\n","\n"];
chores = choresArray.slice(0);
checks = checksArray.slice(0);
t = "";
chore = "";
newChore = true;
writing = false;
waiting = false;
waitTime = 0;
checking = false;
var lineCount = 0;
onEnterFrame = function()
{
   var _loc1_;
   if(delay-- <= 0)
   {
      delay = Math.random() * 10 + 3;
      if(newChore)
      {
         if(chores.length == 0)
         {
            t = "";
            lineCount = 0;
            chores = choresArray.slice(0);
            checks = checksArray.slice(0);
         }
         _loc1_ = int(Math.random() * chores.length);
         chore = chores[_loc1_];
         checkmark = checks[_loc1_];
         chores.splice(_loc1_,1);
         checks.splice(_loc1_,1);
         waitTime = int(Math.random() * 5) + 3;
         newChore = false;
         writing = true;
      }
      if(writing)
      {
         if(chore.length > 0)
         {
            t += chore.substr(0,1);
            if(chore.substr(0,1) == "\n")
            {
               lineCount++;
            }
            chore = chore.substr(1);
         }
         else
         {
            writing = false;
            waiting = true;
         }
      }
      if(waiting)
      {
         if(waitTime > 0)
         {
            waitTime--;
         }
         else
         {
            waiting = false;
            checking = true;
         }
      }
      if(checking)
      {
         if(checkmark.length > 0)
         {
            t += checkmark.substr(0,1);
            if(checkmark.substr(0,1) == "\n")
            {
               lineCount++;
            }
            checkmark = checkmark.substr(1);
         }
         else
         {
            checking = false;
            newChore = true;
         }
      }
      if(lineCount > 4)
      {
         t = t.substr(t.indexOf("\n") + 1);
         lineCount--;
      }
      code.text = t;
   }
};
