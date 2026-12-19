#!/usr/bin/env python3
"""Original maze-aware bot; no external dependencies beyond the official SDK DLL."""
import json, math, sys, collections
from sim_client import SimClient
sim=SimClient()
_ = sim.rules()
prev_fire=False
last_fired=-100
scan_tick=-100
scan_angle=None
scan_enemy=None
prev_round=None
last_say=-100
laser_goal=None
laser_scan_tick=-100

def norm(a): return (a+180)%360-180
def direction(dx,dy): return math.degrees(math.atan2(dx,-dy))%360

def maze_path(maze, start, goals):
    w,h=int(maze['width']),int(maze['height']); s=float(maze['scale'])
    def cell(x,y): return (max(0,min(w-1,int(x/s))),max(0,min(h-1,int(y/s))))
    p=cell(*start); blocked=set()
    for x1,y1,x2,y2 in maze.get('walls',[]):
        if abs(x1-x2)<1e-5:
            k=round(x1/s); a=round(min(y1,y2)/s); b=round(max(y1,y2)/s)
            for j in range(a,b): blocked.add(frozenset(((k-1,j),(k,j))))
        elif abs(y1-y2)<1e-5:
            k=round(y1/s); a=round(min(x1,x2)/s); b=round(max(x1,x2)/s)
            for i in range(a,b): blocked.add(frozenset(((i,k-1),(i,k))))
    queue=collections.deque([p]); prev={p:None}
    while queue:
        v=queue.popleft()
        for q in ((v[0]+1,v[1]),(v[0]-1,v[1]),(v[0],v[1]+1),(v[0],v[1]-1)):
            if 0<=q[0]<w and 0<=q[1]<h and q not in prev and frozenset((v,q)) not in blocked:
                prev[q]=v;queue.append(q)
    opts=[]
    for weight, x,y,tag in goals:
        q=cell(x,y)
        if q not in prev:continue
        path=[]; v=q
        while v!=p:path.append(v);v=prev[v]
        path.reverse()
        dist=len(path)+math.hypot(x-(q[0]+.5)*s,y-(q[1]+.5)*s)/s
        opts.append((dist+weight,dist,path,x,y,tag))
    if not opts:return None
    _,dist,path,x,y,tag=min(opts,key=lambda a:a[0])
    if path:
        q=path[0]; tx=(q[0]+.5)*s;ty=(q[1]+.5)*s
    else:tx,ty=x,y
    return dist,tx,ty,tag

for line in sys.stdin:
 try:
    o=json.loads(line)
    if o.get('type')=='end':break
    if o.get('type')!='tick':continue
    tick=int(o['tick']);rnd=int(o['round'])
    if rnd!=prev_round:
        prev_fire=False;last_fired=-100;scan_tick=-100;prev_round=rnd;last_say=-100;laser_goal=None;laser_scan_tick=-100
    me=o['me'];myid=int(o['my_id']);team=me.get('team')
    a={'round':rnd,'tick':tick,'forward':False,'backward':False,'left':False,'right':False,'fire':False}
    if not me.get('alive'):
        prev_fire=False;print(json.dumps(a,separators=(',',':')),flush=True);continue
    sim.load_obs(line)
    x=float(me['x']);y=float(me['y']);angle=float(me['angle']);maze=o['maze'];scale=float(maze['scale'])
    tanks=o.get('tanks',[])
    friends={int(t['id']) for t in tanks if int(t['id'])!=myid and team is not None and t.get('team')==team}
    foes=[t for t in tanks if t.get('alive') and int(t['id'])!=myid and int(t['id']) not in friends]
    if not foes:
        a['thought']='守局'
        a['fire']=False
        # Existing projectiles still matter during aftermath.
        nx,ny,nd=x,y,1e9
        nearest=None
    else:
        nearest=min(foes,key=lambda t:(t['x']-x)**2+(t['y']-y)**2)
        nx,ny=nearest['x'],nearest['y'];nd=math.hypot(nx-x,ny-y)
    goals=[(0,t['x'],t['y'],'enemy') for t in foes]
    if me.get('weapon')=='bullet' and not me.get('equipment') and not me.get('control_locked'):
        goals += [(-2.0,c['x'],c['y'],'crate') for c in o.get('crates',[])]
    route=maze_path(maze,(x,y),goals)
    if route: _,tx,ty,tag=route
    else:tx,ty,tag=nx,ny,'enemy'
    nav_angle=direction(tx-x,ty-y);navdiff=norm(nav_angle-angle)
    weapon=me.get('weapon','bullet');eq=(me.get('equipment') or {}).get('kind')
    if weapon=='bullet' and eq!='el_toro' and tick-scan_tick>=3:
        best=None
        # Search a full circle to account for reflected shots, but prefer less rotation.
        for off in range(-18,19):
            ang=(angle+off*10)%360; rad=math.radians(ang)
            vx=math.sin(rad);vy=-math.cos(rad)
            tr=sim.trace_bullet_hit(x+vx*.28125*scale,y+vy*.28125*scale,
                     vx*.09*scale,vy*.09*scale,owner=myid,max_ticks=90,ticks_left=250)
            hit=tr.get('hit_tank')
            if hit is None or int(hit) not in {int(t['id']) for t in foes}:continue
            if team is not None and (int(tr.get('bounces') or 0)>0 or int(tr.get('ticks') or 999)>25):continue
            if team is None and (int(tr.get('bounces') or 0)>2 or int(tr.get('ticks') or 999)>60):continue
            cost=abs(off)*.4 + float(tr.get('ticks') or 90)*.05 + float(tr.get('bounces') or 0)*1.0
            if best is None or cost<best[0]: best=(cost,ang,int(hit))
        scan_angle=best[1] if best else None;scan_enemy=best[2] if best else None;scan_tick=tick
    if weapon=='bullet' and scan_angle is not None:
        aimed=norm(scan_angle-angle)
        if abs(aimed)<50 or nd<scale*1.4:goal=scan_angle
        else:goal=nav_angle
    elif weapon=='mine' and any(t.get('weapon')=='homing' for t in foes):goal=nav_angle
    elif weapon!='bullet':goal=direction(nx-x,ny-y)
    else:goal=nav_angle
    if weapon=='laser' and tick-laser_scan_tick>=3 and not me.get('trigger_latched'):
        ids={int(t['id']) for t in foes}
        idx=next(i for i,t in enumerate(tanks) if int(t['id'])==myid)
        size=len(tanks);zero=[0]*size
        offsets=range(-12,13) if size<=4 else range(-8,9)
        plans=[]
        for off in offsets:
            turn=zero.copy();turn[idx]=4 if off<0 else 8
            shot=zero.copy();shot[idx]=16
            plan=[turn]*abs(off)+[shot]
            plan += [zero]*(25-len(plan))
            plans.append(plan)
        results=sim.probe(plans,watch=-1)
        offers=[]
        for off,res in zip(offsets,results):
            hits=res.get('hits') or []
            enemyhit=next((h['tick'] for h in hits if h['owner']==myid and h['victim'] in ids),None)
            friendlyhit=next((h['tick'] for h in hits if h['owner']==myid and h['victim'] in friends),None)
            selfhit=next((h['tick'] for h in hits if h['victim']==myid),None)
            if enemyhit and (not friendlyhit or friendlyhit>enemyhit) and (not selfhit or selfhit>enemyhit):
                offers.append((abs(off)*2+enemyhit,off))
        laser_goal=(angle+min(offers)[1]*10)%360 if offers else None
        laser_scan_tick=tick
    if weapon=='laser' and laser_goal is not None:goal=laser_goal
    diff=norm(goal-angle)
    if diff>6:a['right']=True
    elif diff< -6:a['left']=True
    close=nd<scale*1.1 and (o.get('mode')!='brawl' or (tag=='enemy' and (route is None or route[0]<1.4)))
    a['forward']=not close and abs(navdiff)<35 and not me.get('control_locked')
    if not a['forward'] and close and nd<scale*.45 and abs(navdiff)<70:a['backward']=True
    fire=False
    if weapon=='bullet':
        if not prev_fire and tick-last_fired>=4 and me.get('live_bullets',0)<me.get('max_bullets',5):
            rad=math.radians(angle);vx=math.sin(rad);vy=-math.cos(rad)
            tr=sim.trace_bullet_hit(x+vx*.28125*scale,y+vy*.28125*scale,
                     vx*.09*scale,vy*.09*scale,owner=myid,max_ticks=90,ticks_left=250)
            hit=tr.get('hit_tank')
            fire=hit is not None and int(hit) in {int(t['id']) for t in foes} and int(tr.get('ticks') or 999)<=(25 if team is not None else 60) and int(tr.get('bounces') or 0)<=(0 if team is not None else 2)
            if fire and friends:
                # Do not fire across a teammate's immediate vicinity.
                for ally in tanks:
                    if int(ally['id']) not in friends or not ally.get('alive'):continue
                    rx,ry=ally['x']-x,ally['y']-y
                    along=rx*vx+ry*vy
                    if 0<along<scale*3 and abs(rx*vy-ry*vx)<scale*.65:fire=False;break
    elif weapon=='laser':
        if laser_goal is not None and abs(norm(laser_goal-angle))<7 and not prev_fire:
            idx=next(i for i,t in enumerate(tanks) if int(t['id'])==myid)
            zero=[0]*len(tanks);shot=zero.copy();shot[idx]=16
            hits=sim.probe([[shot]+[zero]*10],watch=-1)[0]['hits']
            ids={int(t['id']) for t in foes}
            fire=any(h['owner']==myid and h['victim'] in ids for h in hits) and not any(h['owner']==myid and h['victim'] in friends for h in hits) and not any(h['victim']==myid for h in hits)
    elif weapon=='gatling':
        shot_floor=12 if any(t.get('weapon') in ('gatling','mine') for t in foes) else 0
        fire=abs(norm(direction(nx-x,ny-y)-angle))<45 and nd<scale*5 and int((me.get('gatling') or {}).get('shots_left',20))>shot_floor
    elif weapon=='mine':fire=nd<scale*.9 and not prev_fire
    elif weapon=='frag' and me.get('my_frag'):
        frag=me['my_frag'];fire=frag.get('can_detonate') and math.hypot(nx-frag['x'],ny-frag['y'])<scale*.55 and not prev_fire
    elif weapon=='frag':
        fire=not prev_fire and abs(norm(direction(nx-x,ny-y)-angle))<12 and nd<scale*6
        if fire:
            idx=next(i for i,t in enumerate(tanks) if int(t['id'])==myid)
            zero=[0]*len(tanks);shot=zero.copy();shot[idx]=16
            hits=sim.probe([[shot]+[zero]*80],watch=-1)[0]['hits']
            selfhit=next((h['tick'] for h in hits if h['victim']==myid),None)
            enemyhit=next((h['tick'] for h in hits if h['owner']==myid and h['victim'] in {int(t['id']) for t in foes}),None)
            if selfhit and (not enemyhit or selfhit<enemyhit):fire=False
    elif weapon=='remote' and me.get('my_rc_missile'):
        mis=me['my_rc_missile'];goal=direction(nx-mis['x'],ny-mis['y']);d=norm(goal-mis['angle']);a['left']=d< -8;a['right']=d>8;a['forward']=False;a['backward']=False
    else:fire=not prev_fire and abs(norm(direction(nx-x,ny-y)-angle))<12 and nd<scale*6
    if eq=='el_toro' and weapon=='bullet':
        reach=2.5 if any(t.get('weapon') in ('laser','death_ray','gatling') for t in foes) else .8
        fire=not prev_fire and nd<scale*reach and abs(norm(direction(nx-x,ny-y)-angle))<14
    a['fire']=bool(fire)
    if fire:last_fired=tick
    if 0<tick-last_fired<=2:a['forward']=False
    prev_fire=bool(fire)
    if not foes:a.update({'forward':False,'backward':False,'left':False,'right':False,'fire':False})
    if 'thought' not in a:a['thought']='锁敌' if fire else ('找箱' if tag=='crate' else '机动')
    # Test short movement branches against currently visible live projectiles.
    if any((q['x']-x)**2+(q['y']-y)**2<(scale*3)**2 for q in o.get('bullets',[])+o.get('projectiles',[])+o.get('mines',[])) or o.get('lasers') or o.get('death_rays'):
        idx=next(i for i,t in enumerate(tanks) if int(t['id'])==myid)
        base=(1 if a['forward'] else 0)|(2 if a['backward'] else 0)|(4 if a['left'] else 0)|(8 if a['right'] else 0)
        choices=[base,0,1,2,4,8,5,9,6,10]
        horizon=20 if any(q.get('kind')=='homing' and (q['x']-x)**2+(q['y']-y)**2<(scale*4)**2 for q in o.get('projectiles',[])) else 8
        plans=[]
        for key in choices:
            row=[0]*len(tanks);row[idx]=key
            plans.append([row]*horizon)
        results=sim.probe(plans,watch=myid)
        scored=[((v.get('hit_tick') or 99),k) for k,v in zip(choices,results)]
        current=scored[0][0];best=max(scored,key=lambda z:(z[0], z[1]==base, z[1] in (0,1,2)))
        if current<horizon and best[0]>current:
            key=best[1];a['forward']=bool(key&1);a['backward']=bool(key&2);a['left']=bool(key&4);a['right']=bool(key&8);a['fire']=False;a['thought']='避弹';prev_fire=False
    if team is not None and nearest is not None and tick-last_say>=20:
        a['say']=f'敌{nearest["id"]} {round(nx/scale)},{round(ny/scale)}';last_say=tick
    print(json.dumps(a,ensure_ascii=False,separators=(',',':')),flush=True)
 except Exception as e:
    print('ERROR',repr(e),file=sys.stderr,flush=True)
    try:print(json.dumps({'round':o.get('round',1),'tick':o.get('tick',0),'forward':False,'backward':False,'left':False,'right':False,'fire':False}),flush=True)
    except Exception:pass
