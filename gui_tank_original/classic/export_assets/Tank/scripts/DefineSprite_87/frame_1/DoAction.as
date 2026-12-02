code.text = "";
leftScore = 0;
rightScore = 0;
leftPaddleY = 2;
rightPaddleY = 2;
ballX = 4;
ballY = int(Math.random() * 3) + 1;
ballVelX = int(Math.random() <= 0.5 ? -1 : 1);
ballVelY = int(Math.random() <= 0.5 ? -1 : 1);
onEnterFrame = function()
{
   if(delay-- <= 0)
   {
      delay = 5;
      ballX += ballVelX;
      ballY += ballVelY;
      if(ballVelX < 0)
      {
         if(ballY < leftPaddleY)
         {
            leftPaddleY--;
         }
         else if(ballY > leftPaddleY)
         {
            leftPaddleY++;
         }
      }
      else if(ballVelX > 0)
      {
         if(ballY < rightPaddleY)
         {
            rightPaddleY--;
         }
         else if(ballY > rightPaddleY)
         {
            rightPaddleY++;
         }
      }
      if(ballX == 1)
      {
         ballVelX = 1;
      }
      if(ballX == 7)
      {
         ballVelX = -1;
      }
      if(ballY == 0)
      {
         ballVelY = 1;
      }
      if(ballY == 5)
      {
         ballVelY = -1;
      }
      t = "         \n         \n         \n         \n         \n         \n";
      t = t.substr(0,leftPaddleY * 10) + "" + t.substr(leftPaddleY * 10 + 1);
      t = t.substr(0,rightPaddleY * 10 + 8) + "▍" + t.substr(rightPaddleY * 10 + 9);
      t = t.substr(0,ballY * 10 + ballX) + "·" + t.substr(ballY * 10 + ballX + 1);
      code.text = t;
   }
};
