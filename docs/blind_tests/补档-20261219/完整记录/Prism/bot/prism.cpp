#include <bits/stdc++.h>
#include "json.hpp"
#include "tank_sim.h"
using namespace std;
using J=nlohmann::json;
using Clock=chrono::steady_clock;
Clock::time_point start;
double ms(){return chrono::duration<double,milli>(Clock::now()-start).count();}
constexpr double rad=M_PI/180;
struct P{
 double x=0,y=0;
 P operator+(P b)const{return {x+b.x,y+b.y};} P operator-(P b)const{return {x-b.x,y-b.y};} P operator*(double t)const{return {x*t,y*t};}
 double dot(P b)const{return x*b.x+y*b.y;} double cross(P b)const{return x*b.y-y*b.x;} double sq()const{return dot(*this);} double len()const{return sqrt(sq());} double ang()const{return atan2(x,-y)/rad;}
};
P dir(double a){return {sin(a*rad),-cos(a*rad)};} double wrap(double a){return remainder(a,360.);}
double dist(P a,P b){return (a-b).len();}
double segment(P a,P b,P p){P d=b-a;return dist(p,a+d*clamp((p-a).dot(d)/(1e-12+d.sq()),0.,1.));}
double S; int W,H;
P pos(const J &t){return {t["x"].get<double>()/S,t["y"].get<double>()/S};}
P point(const J &t){return {t[0].get<double>()/S,t[1].get<double>()/S};}
struct Wall{double x,y,z,w;bool has(P p,double r=0)const{return p.x>=x-r&&p.x<=z+r&&p.y>=y-r&&p.y<=w+r;}};
vector<vector<Wall>> walls; vector<vector<int>> adj,dd;
int cell(P p){return clamp(int(p.y),0,H-1)*W+clamp(int(p.x),0,W-1);} P mid(int i){return {i%W+.5,i/W+.5};}
bool solid(P p,double r=0){for(auto &b:walls[cell(p)])if(b.has(p,r))return true;return false;}
bool clear(P a,P b,double r=0){int n=1+int(dist(a,b)*16);P d=(b-a)*(1./n);for(int i=0;i<=n;i++,a=a+d)if(solid(a,r))return false;return true;}
void init(const J&m){S=m["scale"];W=m["width"];H=m["height"];double h=m["wall_thickness"].get<double>()/2;int N=W*H;walls.assign(N,{});adj.assign(N,{});dd.assign(N,vector<int>(N,999));
 for(auto &w:m["walls"]){double a[4];for(int i=0;i<4;i++)a[i]=floor(w[i].get<double>());Wall b{(min(a[0],a[2])-h)/S,(min(a[1],a[3])-h)/S,(max(a[0],a[2])+h)/S,(max(a[1],a[3])+h)/S};for(int i=0;i<N;i++)if(b.has(mid(i),.98))walls[i].push_back(b);}
 for(int i=0;i<N;i++)for(int j:{i+1,i-1,i+W,i-W})if(j>=0&&j<N&&dist(mid(i),mid(j))<1.1&&clear(mid(i),mid(j)))adj[i].push_back(j);
 for(int i=0;i<N;i++){vector<int> q{i};dd[i][i]=0;for(size_t k=0;k<q.size();k++)for(int j:adj[q[k]])if(dd[i][j]==999){dd[i][j]=dd[i][q[k]]+1;q.push_back(j);}}
}
double path(P a,P b){int i=cell(a),j=cell(b);return i==j?dist(a,b):dd[i][j]+.25*dist(a,b);}
P waypoint(P a,P b,double r=.29){int i=cell(a),j=cell(b);if(i==j||clear(a,b,r))return b;P goal=mid(i);for(int k=0;k<5&&i!=j;k++){int z=i;for(int n:adj[i])if(dd[n][j]<dd[z][j])z=n;if(z==i)break;i=z;if(clear(a,mid(i),r))goal=mid(i);else if(k==0)goal=mid(i)*.5+goal*.5;else break;}return goal;}
struct Tank{P p,v;double a;int id,slot;bool ally,shield;string gun;};
Tank me;vector<Tank> others;P last[16];bool known[16];int focusUntil[16],tick,id,prevAct,lastShot=-100,roundNo=-1;string gun;bool shield;int actions[]={0,1,2,4,8,5,9,6,10};
int turn(int a){return (a&8?1:0)-(a&4?1:0);} double speed(int a){return (a&1?.08:0)-(a&2?.05:0);}
struct Pose{P p;double a;};
Pose move(Pose x,int k){double t=turn(k)*10;P p=x.p+dir(x.a+.6*t)*speed(k);if(!solid(p,.252))x.p=p;x.a=round((x.a+t)/10)*10;return x;}
// Wall reflections use the seven substeps documented by the SDK.
bool bounce(P &p,P &v,int steps=7){bool hit=false;P d=v*(1./steps);for(int j=0;j<steps;j++){
 if(solid(p+d)){hit=true;bool X=!solid(p+P{-d.x,d.y}),Y=!solid(p+P{d.x,-d.y});if(X||!Y)d.x=-d.x;if(Y||!X)d.y=-d.y;}
 p=p+d;
 }v=d*steps;return hit;}
struct Shot{double score=0;int target=-1,eta=999;bool bank=false;};
Shot shot(Pose x,int horizon){P u=dir(x.a),p=x.p+u*.28125,v=u*.09;Shot s;bool bank=false;bool laser=gun=="laser";if(solid(p))return s;
 for(int t=1;t<=horizon;t++){
 bank|=bounce(p,v);if((bank||t>1)&&dist(p,x.p)<.265){if(t<=6||laser)return {};break;}
 for(auto &e:others){P ep=e.p+e.v*min(double(t+1),6.);double d=dist(p,e.p),lead=dist(p,ep);if(e.ally){if(min(d,lead)<.33)return {};continue;}
 double miss=min(d+.014,lead); if(miss>.24)continue;
 double z=(1.-.45*miss/.24)*exp(-t/(laser?100.:26.))*(bank?.85:1.);if(z>s.score)s={z,e.id,t,bank};
 }
 }return s;}
// Only remembered, previously visible mine coordinates are used here.
struct Mine{P p;int active;};vector<Mine> memory;
void remember(const J&o){
 for(auto&m:o["mines"])if(m["settled"].get<bool>()){
  P q=pos(m);bool found=false;for(auto&b:memory)if(dist(b.p,q)<.035)found=true;
  if(!found)memory.push_back({q,tick+m["deadly_delay"].get<int>()});
 }
 for(auto&e:o["events"])if(e["kind"]=="detonated"&&e["weapon"]=="mine"){
  P q=pos(e);memory.erase(remove_if(memory.begin(),memory.end(),[&](Mine b){return dist(b.p,q)<.05;}),memory.end());
 }
}
// Select a launch whose startup flight ends nearer the opponent than the launcher.
double missile(Pose x,Tank &target){P u=dir(x.a),q=x.p+u*.315,v=u*.09;double risk=0;
 if(solid(q))return -10;
 for(int t=1;t<=50;t++){
  bounce(q,v,5);if(dist(q,x.p)<.31)return -5;
  for(auto&e:others)if(e.ally&&dist(q,e.p)<.4)return -4;
  if(dist(q,target.p)<.2)return 5.-t*.04;
  if(dist(q,x.p)<.65&&t>6)risk+=.1;
 }
 double a=path(q,target.p),b=path(q,x.p);return min(3.,b-a)-a*.24-risk;
}
struct Risk{P p;double radius;P vel;};
constexpr int L=15;vector<Risk> risks[L+1];vector<pair<P,P>> rays;bool urgent;
void threats(const J&o){urgent=false;rays.clear();for(auto&r:risks)r.clear();for(string key:{"bullets","projectiles"})for(auto&b:o[key]){
 P p=pos(b),v{b["vx"].get<double>()/S,b["vy"].get<double>()/S};string kind=b.value("kind","bullet");if(dist(me.p,p)>(.08+v.len())*L+.45)continue;
 int ttl=b.contains("ticks_left")&&b["ticks_left"].is_number()?b["ticks_left"].get<int>():L;
 for(int t=1;t<=min(L,ttl);t++){
 bool hit=bounce(p,v,kind=="bullet"?7:5);if(kind=="fragment"&&(hit||!b["armed"].get<bool>()))break;
 if(b["owner"]==id&&ttl==250&&t==1&&!hit)continue;
 if(dist(me.p,p)<.45+.08*t){risks[t].push_back({p,kind=="frag"?.42:.27,v});if(dist(me.p,p)<.6)urgent=true;}
 }}
 for(auto&e:o["tanks"])if(e["alive"].get<bool>()&&e["id"]!=id&&e["equipment"].is_object()&&e["equipment"]["kind"]=="el_toro"&&e["equipment"]["phase"]!="ready"){
 P q=pos(e);P u=dir(e["angle"].get<double>());if(dist(q,me.p)<3.1){urgent=true;for(int t=1;t<=L;t++)risks[t].push_back({q+u*(t*.16),.56,u*.16});}
 }
 for(auto&r:o["death_rays"])if(r["owner"]!=id){P origin=point(r["origin"]);P end=r["phase"]=="charging"?origin+dir(r["angle"].get<double>())*30:point(r["end"]);
 rays.emplace_back(origin,end);urgent=true;}
 for(auto&r:o["lasers"]){auto &a=r["points"];for(int i=1;i<(int)a.size();i++)if(dist(point(a[i]),me.p)<1.8)rays.emplace_back(point(a[i-1]),point(a[i]));urgent=true;}
 remember(o);
 for(auto&m:memory)if(dist(m.p,me.p)<1.6){for(int t=max(1,m.active-tick);t<=L;t++)risks[t].push_back({m.p,.43});}

}
struct Plan{int k,next,n;double val;bool fire;int key(int t)const{return t<n?k:next;}};
tank_sim::SimClient sim;
// Keep diverse first-step options; only try the more expensive recovery pass
// when every high-value plan is lethal in the SDK sandbox.
int safePlan(vector<Plan>&plans,int count,int N,int horizon,bool retry=true){
 vector<uint8_t> keys(count*N*horizon);for(int i=0;i<count;i++)for(int t=0;t<horizon;t++)keys[(i*horizon+t)*N+me.slot]=plans[i].key(t)|((!t&&plans[i].fire)?16:0);
 J res=J::parse(sim.probe_raw(keys,N,horizon,id));double top=-1e9;int best=0;
 for(int i=0;i<count;i++){auto&r=res["results"][i];double z=plans[i].val;if(!r["hit_tick"].is_null())z-=5000-200*r["hit_tick"].get<int>();for(auto&h:r["hits"])if(h["owner"]==id)for(auto&e:others)if(e.id==h["victim"])z+=e.ally?-500:4;
 if(z>top)top=z,best=i;}
 if(retry&&!res["results"][best]["hit_tick"].is_null()&&ms()<7){
  int more=N>=5?24:45;
  vector<Plan> alt;alt.reserve(more);
  for(int i=0;i<more;i++){
   int k=actions[i%9],row=i/9,steer=k&12,drive=k&3;
   int next=row==0?k:row==1?(drive==1?2:1):row==2?drive:row==3?(steer==4?9:5):(steer==4?10:6);
   alt.push_back({k,next,row<2?2:row+1,-1.,false});
  }
  int pick=safePlan(alt,more,N,horizon,false);
  if(alt[pick].val>top){plans.push_back(alt[pick]);return (int)plans.size()-1;}
 }
 if(!retry)plans[best].val=top;
 return best;
}
// Restrict the search to permitted visible observation branches. Test laser shots
// through the real bounce and shield model instead of approximating them by bullets.
int laserShot(int N,int desired){
 const int h=9;vector<uint8_t> keys(27*N*h);int i=0;
 for(int k:actions)for(int n:{0,1,2}){for(int t=0;t<h;t++)keys[(i*h+t)*N+me.slot]=t?n:(k|16);i++;}
 J res=J::parse(sim.probe_raw(keys,N,h,id));double best=0;int selected=-1;
 for(int j=0;j<i;j++){
  auto&r=res["results"][j];if(!r["hit_tick"].is_null())continue;
  double z=0;for(auto&b:r["hits"])if(b["owner"]==id)for(auto&e:others)if(e.id==b["victim"])z+=e.ally?-500:20-b["tick"].get<int>();
  if(z>0){int k=actions[j/3];z+=(k==desired?.4:0)-(k&3?.2:0);if(z>best)best=z,selected=k;}
 }return selected;
}
J output(int a,string state,int target=-1){prevAct=a;if(a&16)lastShot=tick;J out={{"round",roundNo},{"tick",tick},{"forward",bool(a&1)},{"backward",bool(a&2)},{"left",bool(a&4)},{"right",bool(a&8)},{"fire",bool(a&16)},{"thought",state}};
 if(tick%10==0&&target>=0)out["say"]="集火 "+to_string(target)+" · "+state;return out;}
J play(const J&o,const string&line){tick=o["tick"];id=o["my_id"];auto&m=o["me"];if(!tick||roundNo!=o["round"]||walls.empty()){fill(begin(focusUntil),end(focusUntil),-1);memory.clear();init(o["maze"]);roundNo=o["round"];fill(begin(known),end(known),false);prevAct=0;lastShot=-100;}
 if(!m["alive"].get<bool>())return output(0,"");
 others.clear();int slot=0;for(auto&t:o["tanks"]){int i=t["id"];P p=pos(t);bool same=m.contains("team")&&!m["team"].is_null()&&t.contains("team")&&m["team"]==t["team"];
 Tank e{p,known[i]?p-last[i]:P{},t["angle"],i,slot++,same,t["equipment"].is_object()&&t["equipment"]["kind"]=="shield",t["weapon"]};known[i]=true;last[i]=p;if(i==id)me=e;else if(t["alive"].get<bool>())others.push_back(e);}
 gun=me.gun;shield=me.shield;P p=me.p;Pose x{p,me.a};bool latch=m["trigger_latched"];
 double best=1e6;Tank *enemy=nullptr;for(auto&e:others)if(!e.ally){double z=path(p,e.p);if(clear(p,e.p))z=dist(p,e.p)*.76;for(auto&msg:o["team_msgs"])if(msg["text"].get<string>().find("集火 "+to_string(e.id))==0)focusUntil[e.id]=tick+9;
 if(focusUntil[e.id]>=tick)z-=.85;
 if(z<best)best=z,enemy=&e;}
 int target=enemy?enemy->id:-1;P goal=enemy?enemy->p:mid(cell(p));double range=dist(p,goal);bool seen=enemy&&clear(p,goal);string state=enemy?"穿巷追击":"清场避险";
 if(!m["my_rc_missile"].is_null()){auto&b=m["my_rc_missile"];P q=pos(b);P v{b["vx"].get<double>(),b["vy"].get<double>()};double a=b["angle"];P next=waypoint(q,goal,.11);double da=wrap((next-q).ang()-a+.65*wrap(a-v.ang()));return output(da>7?8:da< -7?4:0,"导弹制导",target);}
 if(!m["my_death_ray"].is_null())return output(0,"死光锁定",target);
 bool avoidBeam=!o["death_rays"].empty()||!o["lasers"].empty();
 int enemyCount=0,allies=0;for(auto&e:others)if(e.ally)allies++;else enemyCount++;
 bool multi=slot>=4,ffa=multi&&allies==0&&enemyCount>=2;
 
 bool loot=false;if(enemy&&gun=="bullet"&&(!seen||range>2.4))for(auto&c:o["crates"]){P q=pos(c);string kind=c["weapon"].is_null()?c["equip"].get<string>():c["weapon"].get<string>();double factor=kind=="death_ray"?.25:kind=="laser"||kind=="shield"?.5:kind=="mine"||kind=="el_toro"?3.:1.2;if(ffa){if(kind=="homing"||kind=="mine"||kind=="frag"||kind=="el_toro")continue;
 if(kind=="death_ray"||kind=="laser"||kind=="shield")factor*=.45;}
 double z=path(p,q)*factor;if(z<best){best=z;goal=q;loot=true;state="争夺补给";}}
 
 bool hiding=false;
 bool huntingMissile=false;
 for(auto&b:o["projectiles"])if(b["kind"]=="homing"&&b["locked"].get<bool>()&&b["target"]==id&&dist(pos(b),p)<3.5){
  P q=pos(b);double top=-1e6;for(int i=0;i<W*H;i++)if(dd[cell(p)][i]<=3){P z=mid(i);double sc=path(q,z)+.5*adj[i].size()-.45*dd[cell(p)][i]-(clear(q,z)?1.:0.);if(sc>top)goal=z,top=sc;}
  huntingMissile=true;hiding=true;
 }
 P wp=waypoint(p,goal);double desire=(wp-p).ang();if(!enemy&&!huntingMissile)desire=me.a;
 bool toro=m["equipment"].is_object()&&m["equipment"]["kind"]=="el_toro";
 bool homing=gun=="homing",inflight=false;
 for(auto&b:o["projectiles"])if(b["owner"]==id&&b["kind"]=="homing")inflight=true;
 bool normal=gun=="bullet",beam=gun=="death_ray",mine=gun=="mine",laser=gun=="laser",remote=gun=="remote",gat=gun=="gatling";
 bool frag=!m["my_frag"].is_null();bool det=false;if(frag){P f=pos(m["my_frag"]);for(auto&e:others)if(!e.ally&&dist(e.p,f)<1.15&&clear(f,e.p)&&(!clear(f,p)||dist(f,p)>1.3))det=true;}
 int freeSlots=m["max_bullets"].get<int>()-m["live_bullets"].get<int>();
 bool can=enemy&&!frag&&!inflight&&(normal?m["live_bullets"].get<int>()<m["max_bullets"].get<int>():!latch);
 if(!huntingMissile&&(inflight||frag)&&enemy){
 P q=enemy->p;if(frag)q=pos(m["my_frag"]);else for(auto&b:o["projectiles"])if(b["owner"]==id&&b["kind"]=="homing")q=pos(b);
 double top=-100;for(int i=0;i<W*H;i++){double d=dd[cell(p)][i];if(d>4)continue;P z=mid(i);double v=min(path(q,z),7.)+.6*min(dist(enemy->p,z),6.)-(clear(z,q)?.0:-2)-.62*d+.18*adj[i].size();if(v>top)top=v,goal=z;}
 wp=waypoint(p,goal);desire=(wp-p).ang();hiding=true;
 }
 if(beam&&enemy)desire=(enemy->p-p).ang();
 bool dry=normal&&!freeSlots;
 double danger=enemy?abs(wrap((p-enemy->p).ang()-enemy->a)):180.;
 bool retreat=enemy&&seen&&!shield&&(dry||(danger<36&&range<2.05&&normal&&freeSlots<3));
 if(homing&&can){double top=.1;for(int a=0;a<360;a+=10){double z=missile({p,double(a)},*enemy)-.012*abs(wrap(a-me.a));if(z>top)desire=a,top=z;}}
 if(!huntingMissile&&can&&!homing&&!toro&&(!normal||tick-lastShot>=4)&&!beam&&!mine&&!loot&&(!seen||laser)&&range<(laser?10:4.8)){
 double top=normal&&freeSlots<=2?.24:.07;for(int a=0;a<360;a+=10){Shot s=shot({p,double(a)},laser?120:55);double z=s.score-.0014*abs(wrap(a-me.a));if(z>top){top=z;desire=a;state="折射瞄准";}}
 }
 threats(o);int sure=-1;
 if(laser&&can&&!avoidBeam&&ms()<6){sim.load_obs(line);sure=laserShot(slot,0);}
 vector<Plan> plans;plans.reserve(100);double da=wrap(desire-me.a);int steer=da>5?8:da< -5?4:0;
 for(int k:actions){Pose f=move(x,k);double delta=abs(wrap(desire-f.a));double value=-(delta*.095)+(turn(k)==turn(steer)?.55:0);bool fire=det&&!latch;
 if(enemy){bool advance=hiding||(!beam&&(!seen||loot||range>1.25||danger>70)&&!retreat);
 int drive=advance&&abs(da)<56?1:(!advance&&(retreat||range<1.45)&&abs(da)<70?2:0);
 if(retreat&&range<2.65){value+=45*(dist(f.p,enemy->p)-range);if(dry)value+=.085*delta;}
 
 if(advance&&abs(da)<30&&range>1.5)value+=.6*(k&1);if((k&3)==drive)value+=1.15;if(k&1&&dist(p,f.p)<.02)value-=2;}
 else value=k?-.5:0;
 if(can){if(laser){fire=k==sure;if(fire)value+=45;}
 else if(toro){fire=m["equipment"]["phase"]=="ready"&&!latch&&(delta<16||tick<3);for(auto&e:others)if(e.ally&&segment(p,p+dir(f.a)*2.8,e.p)<.55)fire=false;}
 else if(homing){double z=missile(f,*enemy);fire=z>.38;if(fire)value+=z*2;}
 else if(beam){fire=delta<6;for(auto&e:others)if(e.ally&&segment(p,p+dir(f.a)*30,e.p)<.55)fire=false;}
 else if(mine){fire=tick-lastShot>1&&delta<42; if((k&1)&&delta<50)value+=2;}
 else if(remote)fire=enemy->gun!="death_ray"&&(delta<18&&clear(f.p,f.p+dir(f.a)*.8));
 else if(gat)fire=delta<20&&clear(f.p,f.p+dir(f.a)*.9);
 else {Shot s=shot(f,laser?120:55);double threshold=normal?(freeSlots>=4?.095:freeSlots==3?.16:freeSlots==2?.25:.39):.105;
 if(ffa&&normal)threshold=max(threshold,freeSlots>=4?.14:freeSlots==3?.21:.32);
 if(s.score>threshold&&(tick-lastShot>=(ffa?(freeSlots>3?6:11):freeSlots>3?5:9)||s.eta<5||!normal)){fire=true;value+=6+13*s.score;}}
 }
 
 if(fire&&!normal)value+=4;
 
 if((prevAct&15)==k)value+=.14;
 if(ffa&&enemy&&!seen&&!loot&&!hiding&&gun=="bullet"&&tick%180<20&&tick>180&&solid(p,.3)){
  value+=18*(dist(p,mid(cell(p)))-dist(f.p,mid(cell(p))));
 }
 for(int next:actions){Pose y=x;double penalty=0;int n=k==next?L:3;
 for(int t=1;t<=L;t++){y=move(y,t<=n?k:next);double bad=0;
 for(auto&r:risks[t]){double d=dist(y.p,r.p)-r.radius;if(d<.16)bad=max(bad,d<0?24.-d*22:(.16-d)*38);
 if(d<.31&&r.vel.sq()>.001){P sep=y.p-r.p;double side=abs(sep.cross(r.vel))/r.vel.len();if(sep.dot(r.vel)>0&&side<.285)bad=max(bad,(.285-side)*24.);}
}
 if(t>=5)for(auto&r:rays){double d=segment(r.first,r.second,y.p);if(d<.48)bad=max(bad,(.48-d)*50);}
 if(hiding&&t==L&&dist(p,wp)>.2)penalty+=7*(dist(y.p,wp)-dist(p,wp));
 penalty+=bad*(L+1-t)/L;
 }
 plans.push_back({k,next,n,value-penalty-.3*dist(y.p,wp),fire});if(!hiding&&!urgent&&risks[8].empty()&&risks[14].empty()&&memory.empty())break;}
 }
 sort(plans.begin(),plans.end(),[](auto&a,auto&b){return a.val>b.val;});int choice=0;
 if((urgent||plans[0].fire||plans[0].val< -18)&&ms()<9){sim.load_obs(line);int count=urgent?min(16,(int)plans.size()):min(4,(int)plans.size());
 if(urgent){if(avoidBeam)count=min(slot>4?15:27,(int)plans.size());for(int i=0;i<9&&i<count;i++){int j=i;while(j<(int)plans.size()&&plans[j].k!=actions[i])j++;if(j<(int)plans.size())swap(plans[i],plans[j]);}}
 choice=safePlan(plans,count,slot,avoidBeam?17:urgent?13:9);
 // Verify that a fresh projectile leaves at least one viable escape route.
 if(multi&&allies==0&&normal&&!toro&&plans[choice].fire&&!urgent&&ms()<5){
  vector<Plan> escapes;for(int next:actions)escapes.push_back({plans[choice].k,next,1,0,true});
  int which=safePlan(escapes,9,slot,23,false);
  if(escapes[which].val< -100)plans[choice].fire=false;
 }}
 auto ans=plans[choice];if(huntingMissile)state="甩开追踪";else if(avoidBeam)state="躲避光束";else if(inflight)state="导弹脱离";else if(ans.fire)state=det?"破片引爆":"开火压制";else if(urgent)state="规避弹道";else if(retreat)state="保弹后撤";else if(seen&&!loot)state="正面截击";
 return output(ans.k|(ans.fire?16:0),state,target);
}
int main(){ios::sync_with_stdio(false);cin.tie(nullptr);string line;while(getline(cin,line)){start=Clock::now();try{auto o=J::parse(line);if(o["type"]=="end")break;cout<<play(o,line).dump()<<endl;}catch(exception&e){cerr<<e.what()<<'\n';cout<<"{}"<<endl;}}}
