display.text = "";
secretMessages = ["        Ich will nicht meine Hare schnitzen","        Do you feel lucky, punk","        A tank, a tank! My horse for a tank! ","        Siberia EVER","        PoKeR FaCe ♥ ◆ ♣ ♠"];
secretMessage = int(Math.random() * secretMessages.length);
i = 0;
onEnterFrame = function()
{
   if(delay-- <= 0)
   {
      delay = 5;
      display.text = secretMessages[secretMessage].substr(i++,8);
      if(i > secretMessages[secretMessage].length)
      {
         i = 0;
      }
   }
};
