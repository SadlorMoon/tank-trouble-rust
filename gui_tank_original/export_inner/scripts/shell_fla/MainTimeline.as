package shell_fla
{
   import flash.display.AVM1Movie;
   import flash.display.Loader;
   import flash.display.MovieClip;
   import flash.events.Event;
   import flash.events.IOErrorEvent;
   import flash.events.ProgressEvent;
   import flash.events.TimerEvent;
   import flash.net.LocalConnection;
   import flash.net.URLRequest;
   import flash.text.TextField;
   import flash.utils.Timer;
   
   [SWF(width="712", height="490", backgroundColor="#ffffff", frameRate="25")]
   public dynamic class MainTimeline extends MovieClip
   {
      
      public var text_loading:TextField;
      
      public var firstt:Boolean;
      
      public var timer:Timer;
      
      public var loader:Loader;
      
      public var server:LocalConnection;
      
      public function MainTimeline()
      {
         super();
         addFrameScript(0,this.frame1);
      }
      
      public function out(param1:String) : void
      {
      }
      
      public function reset(param1:* = null) : void
      {
         this.out("reset");
         if(this.loader != null && this.contains(this.loader))
         {
            this.loader.unloadAndStop(true);
         }
         removeEventListener(Event.ENTER_FRAME,this.enterhandler);
         this.loader = new Loader();
         this.loader.contentLoaderInfo.addEventListener(Event.COMPLETE,this.loaderComplete);
         this.loader.contentLoaderInfo.addEventListener(ProgressEvent.PROGRESS,this.progressHandler);
         this.loader.contentLoaderInfo.addEventListener(IOErrorEvent.IO_ERROR,this.errorHandler);
         this.loader.load(new URLRequest("TankTroublev40.swf"));
      }
      
      public function progressHandler(param1:ProgressEvent) : void
      {
         this.out("progress" + param1.bytesLoaded);
         this.text_loading.text = "Loading..." + int(100 * param1.bytesLoaded / param1.bytesTotal);
      }
      
      public function loaderComplete(param1:Event) : void
      {
         this.out("complete");
         this.text_loading.visible = false;
         this.loader.contentLoaderInfo.removeEventListener(Event.COMPLETE,this.loaderComplete);
         addChild(this.loader);
         addEventListener(Event.ENTER_FRAME,this.enterhandler);
         if(false && this.server == null)
         {
            this.server = new LocalConnection();
            this.server.connect("tank_as3");
            this.server.client = this;
         }
      }
      
      public function enterhandler(param1:Event) : void
      {
         if((this.loader.content as AVM1Movie).opaqueBackground == 16777214)
         {
            this.reset();
         }
      }
      
      public function errorHandler(param1:Event) : void
      {
         this.text_loading.text = "error";
         this.reset();
      }
      
      public function as3show() : void
      {
         this.reset();
      }
      
      internal function frame1() : *
      {
         stop();
         this.out("stop");
         this.firstt = true;
         this.timer = new Timer(200,1);
         this.timer.addEventListener(TimerEvent.TIMER_COMPLETE,this.reset);
         this.timer.start();
         this.out("timestart");
      }
   }
}

