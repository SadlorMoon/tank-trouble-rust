"""T1 round 3. Run with SDK 1ed96d3, the locked participant directories, and plan.json. Never reuse training data."""
from pathlib import Path
import sys,json,hashlib,subprocess,os,time,shutil,tempfile,collections
here=Path(__file__).resolve().parent
sdk=here/'package'
sys.path.insert(0,str(sdk/'tools'))
import train_4399 as trainer
from _common import classify_round
def read(p):
    return json.loads(p.read_bytes())
def write(p,data):
    temp=p.with_suffix('.tmp')
    temp.write_text(json.dumps(data,indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
    temp.replace(p)
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def index(p):
    return {q.relative_to(p).as_posix():sha(q) for q in sorted(p.rglob('*')) if q.is_file()}
def execute(folder,case,actors,manifest):
    folder.mkdir()
    start=time.monotonic()
    result={'case':case,'status':'error','result':None,'faults':[],'startup_ms':None,'exit':None}
    try:
        with tempfile.TemporaryDirectory(dir=here,prefix='match-') as temp:
            work=Path(temp)
            binary=sdk/'bin/tank_arena.exe'
            for i,actor in enumerate(case['seats']):
                if actor!='laika':
                    src=here/actor
                    assert index(src)==manifest[actor]['files']
                    shutil.copytree(src,work/str(i))
            details=folder/'telemetry.json'
            args=trainer.command_for(binary,case,work,actors,details)
            if '--item-seed' in args:
                args[args.index('--item-seed')+1]=str(plan['item_seed'])
            assert '--timeout-ms' not in args
            write(folder/'command.json',{'argv':args,'case':case,'started_at':time.time()})
            with (folder/'stdout.json').open('wb') as stdout,(folder/'stderr.txt').open('wb') as stderr:
                action=subprocess.run(args,cwd=work,stdout=stdout,stderr=stderr,timeout=180)
            result['exit']=action.returncode
            assert action.returncode==0
            summary=read(folder/'stdout.json'); doc=read(details)
            assert doc['thinking_budget']=={'mode':'standard','timeout_ms':25} and doc['rounds']==1
            assert all(summary[k]==doc[k] for k in ('effective_rules','thinking_budget','seed','rounds','scores','per_slot','total_ticks'))
            info,=doc['round_details']; rules=doc['effective_rules']
            assert info['layout_id'] and doc['seed']==info['seed']==case['seed']
            assert doc['scores']==info['scores'] and info['ticks']==doc['total_ticks']
            assert (info['item_mode'] or info['mode'])==case['mode'] and rules['team_chat']==case['chat']
            if case['draw'] is not None:
                assert rules['item_seed']==plan['item_seed'] and rules['item_index']==case['draw']
                assert set(rules['pool'])==set(trainer.ITEMS) and len(info['opening_items'])==2
                assert (len(set(info['opening_items']))==1)==(case['mode']=='same')
            if len(case['seats'])==4:
                assert [s['team'] for s in info['seats']]==[0,0,1,1]
                if not case['chat']:assert not any(s[k] for s in info['seats'] for k in ('say_received','say_sent','say_delivered'))
            status,outcome,faults=trainer.score(doc,case)
            result.update(status=status,result=outcome,faults=faults,startup_ms=doc['startup_ms'],budget=doc['thinking_budget'],rules=rules,detail=info)
    except Exception as exc:
        result['faults']=[{'error':repr(exc)}]
    result['seconds']=time.monotonic()-start
    write(folder/'result.json',result)
    return result
def schedule():
    for key,pairs in plan['groups'].items():
        kind={'same':'9a','different':'9b'}.get(key,key)
        mode=key if key in ('same','different','brawl') else 'classic'
        n=2 if key.startswith('say_') else 1
        opponent='previous' if key=='previous' else 'laika'
        for i in range(pairs):
            for side in range(2):
                seats=['candidate']*n+[opponent]*n
                yield {'group':kind,'mode':mode,'opponent':opponent,'side':side,'seed':plan['base_seed']+i,'draw':i if mode in ('same','different') else None,'seats':seats[::-1] if side else seats,'candidate_slots':list(range(side*n,side*n+n)),'chat':key!='say_off'}
def main():
    assert sha(here.parent/'plan.json')=='987a31fc17c6be2878141f3d092bec1d7de7b6d8f70affff47a437714125f350'
    manifest=read(here/'frozen.json')
    actors={k:manifest[k] for k in ['candidate','previous']}
    assert index(sdk)==manifest['package'] and all(index(here/name)==obj['files'] for name,obj in actors.items())
    cases=list(schedule()); assert len(cases)==226
    logs=here/'logs'; logs.mkdir(exist_ok=True)
    rows=[]
    for idx,case in enumerate(cases,1):
        f=logs/f'{idx:03d}'
        if (f/'result.json').is_file():
            r=read(f/'result.json')
            assert r['case']==case
        else:
            r=execute(f,case,actors,manifest)
        rows.append(r)
        if idx%10==0 or idx==len(cases) or r['status']!='normal':
            print(idx,case['group'],dict(collections.Counter(e['status'] for e in rows)),flush=True)
        if r['status']=='error':raise RuntimeError(str(r['faults']))
    report=trainer.summarize(rows,dict(kind='teams',cases=cases,version='candidate',versions=actors))
    report['seconds']=sum(r['seconds'] for r in rows)
    report['seed_plan']=plan
    write(here/'summary.json',report)
    print(trainer.table(report))
    assert not report['pair_and_draw_errors']
    assert all(index(here/name)==obj['files'] for name,obj in actors.items())
if __name__=='__main__':
    plan=read(here.parent/'plan.json')
    main()
