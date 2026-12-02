display.text = "";
titleScreen = true;
gameOver = false;
sky = "        ";
fences = "        ";
ground = "████████";
dirt = ["█","█",""];
scrollDelay = 0;
timer = 0;
jump = 0;
score = 0;
highScore = 0;
secretDropped = false;
secretReveal = false;
onEnterFrame = function()
{
   if(scrollDelay-- <= 0 && !gameOver && !secretReveal)
   {
      scrollDelay = 5;
      sky = sky.substr(1,7) + " ";
      if(!secretDropped && score >= 50 && Math.random() > 0.95)
      {
         secretDropped = true;
         sky = sky.substr(0,7) + "♥";
      }
      if(fences.substr(0,1) == "#")
      {
         score++;
      }
      fences = fences.substr(1,7) + " ";
      if(fences.substr(-3,3) != "#  " && fences.substr(-3,3) != "## " && Math.random() > 0.95 - score / 200 && !titleScreen)
      {
         fences = fences.substr(0,7) + "#";
      }
      ground = ground.substr(1,7) + dirt[int(Math.random() * dirt.length)];
   }
   line1 = sky.substr(0,8 - "" + score.length) + score;
   line2 = fences;
   line3 = ground;
   if(!secretReveal)
   {
      if(gameOver)
      {
         line2 = "*" + line2.substr(1,7);
      }
      else if(jump-- > 0)
      {
         if(line1.substr(0,1) == "♥")
         {
            secretReveal = true;
            timer = 0;
         }
         line1 = "π" + line1.substr(1,7);
      }
      else if(fences.substr(0,1) == "#")
      {
         gameOver = true;
         highScore = Math.max(score,highScore);
         timer = 0;
      }
      else
      {
         line2 = "π" + line2.substr(1,7);
      }
   }
   if(secretReveal)
   {
      if(timer < 90 && timer % 20 < 10)
      {
         sky = "♥" + sky.substr(1,7);
      }
      else
      {
         sky = "π" + sky.substr(1,7);
      }
      if(timer >= 90 && timer < 300)
      {
         t = int((timer - 90) / 10) + 1;
         line1 = "\\?wool  ".substr(0,Math.min(8,t)) + line1.substr(t);
         line2 = "_is_cool".substr(0,Math.max(0,t - 8)) + line2.substr(Math.max(0,t - 8));
      }
      if(timer >= 330)
      {
         secretReveal = false;
      }
   }
   if(gameOver)
   {
      line1 = "GAMEOVER";
      if(timer % 60 >= 30 && highScore > 0)
      {
         line1 = "HIGH    ".substr(0,8 - "" + highScore.length) + highScore;
      }
   }
   if(titleScreen)
   {
      line1 = " SHEEP &";
      line2 = "π FENCES";
   }
   display.text = line1 + "\n" + line2 + "\n" + line3;
   timer++;
};
onMouseDown = function()
{
   if(jump <= -3)
   {
      jump = 17;
   }
   if(titleScreen || gameOver && timer >= 60)
   {
      gameOver = false;
      secretDropped = false;
      secretReveal = false;
      score = 0;
      if(titleScreen)
      {
         jump = 17;
      }
      else
      {
         jump = 0;
      }
      titleScreen = false;
      sky = "        ";
      fences = "        ";
   }
};
