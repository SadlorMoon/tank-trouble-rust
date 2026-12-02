code.text = "";
responses = ["What?! \n","!$#*&!  \n","False!  \n","Untrue! \n","So close\n"];
t = "";
computation = "";
var correctAnswer = 0;
answer = "";
response = "";
newComputation = true;
computationTime = 0;
inputting = false;
computing = false;
answering = false;
responding = false;
blink = false;
firstTime = true;
onEnterFrame = function()
{
   var _loc2_;
   var _loc1_;
   var _loc3_;
   var _loc4_;
   if(delay-- <= 0)
   {
      delay = Math.random() * 10 + 3;
      if(computing)
      {
         delay = 8;
      }
      if(newComputation)
      {
         t = t.substr(9);
         _loc2_ = int(Math.random() * 9);
         _loc1_ = int(Math.random() * 9);
         _loc3_ = int(Math.random() * 3);
         computationTime = int(Math.random() * 6 + 4);
         switch(_loc3_)
         {
            case 0:
               computation = String(_loc2_) + "+" + String(_loc1_) + "=";
               correctAnswer = _loc2_ + _loc1_;
               _loc4_ = (Math.random() <= 0.5 ? 1 : -1) * int(Math.random() * 4 + 1);
               answer = String(correctAnswer + _loc4_);
               while(answer.length < 4)
               {
                  answer += " ";
               }
               answer += "\n";
               break;
            case 1:
               computation = String(_loc2_) + "-" + String(_loc1_) + "=";
               correctAnswer = _loc2_ - _loc1_;
               _loc4_ = (Math.random() <= 0.5 ? 1 : -1) * int(Math.random() * 4 + 1);
               answer = String(correctAnswer + _loc4_);
               while(answer.length < 4)
               {
                  answer += " ";
               }
               answer += "\n";
               break;
            case 2:
               computation = String(_loc2_) + "*" + String(_loc1_) + "=";
               correctAnswer = _loc2_ * _loc1_;
               _loc4_ = (Math.random() <= 0.5 ? 1 : -1) * int(Math.random() * 4 + 1);
               answer = String(correctAnswer + _loc4_);
               while(answer.length < 4)
               {
                  answer += " ";
               }
               answer += "\n";
         }
         newComputation = false;
         inputting = true;
      }
      if(inputting)
      {
         if(computation.length > 0)
         {
            t += computation.substr(0,1);
            computation = computation.substr(1);
         }
         else
         {
            inputting = false;
            computing = true;
            delay = 8;
         }
      }
      if(computing)
      {
         if(computationTime > 0)
         {
            computationTime--;
            blink = !blink;
            if(blink)
            {
               t += "█";
            }
            else
            {
               t = t.substr(0,t.length - 1);
            }
         }
         else
         {
            if(blink)
            {
               t = t.substr(0,t.length - 1);
            }
            blink = false;
            computing = false;
            answering = true;
         }
      }
      if(answering)
      {
         if(answer.length > 0)
         {
            t += answer.substr(0,1);
            answer = answer.substr(1);
         }
         else
         {
            if(!firstTime)
            {
               t = t.substr(9);
            }
            answering = false;
            response = responses[int(Math.random() * responses.length)];
            responding = true;
         }
      }
      if(responding)
      {
         if(response.length > 0)
         {
            t += response.substr(0,1);
            response = response.substr(1);
         }
         else
         {
            responding = false;
            newComputation = true;
            firstTime = false;
         }
      }
      code.text = t;
   }
};
