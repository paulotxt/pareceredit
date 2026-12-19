"""Sprint 14, S14-A4: drift of the voice and the music by fps, and the misses
against the frames the picture held (ADR 0027, item 8). Usage:
  python scripts/s14-a4-analise.py logs/s14-a4-r1.json [...]
"""
import json, sys, statistics as st
from collections import defaultdict
T=1000/30
for f in sys.argv[1:]:
    r=json.load(open(f,encoding='utf-8'))
    shown=[p for p in r['presented'] if p['shown']]
    S=r['samples']
    assert len(shown)==len(S),(len(shown),len(S))
    fps={i:c['fps'] for i,c in enumerate(r['clips'])}
    hold=[False]*len(S)
    for i in range(1,len(S)):
        if shown[i]['clip']==shown[i-1]['clip']:
            gap=shown[i]['displayTime']-shown[i-1]['displayTime']
            hold[i]= gap > 1.5*1000/fps[shown[i]['clip']]
    out={}
    for kind in ['voice','music']:
        med=defaultdict(list); miss=[0,0]; missfps=defaultdict(int)
        for i,x in enumerate(S):
            if not x['settled']: continue
            v = x['voice'] if kind=='voice' else (x['music'][0] if x['music'] else None)
            if v is None: continue
            v*=1000; med[fps[x['clip']]].append(v)
            if abs(v)>T:
                after= any(hold[j] for j in range(max(0,i-3),i+1) if S[j]['clip']==x['clip'])
                miss[0 if after else 1]+=1; missfps[fps[x['clip']]]+=1
        print(f[-7:-5], kind, 'median by fps', {k:round(st.median(v),1) for k,v in med.items()}, 'misses after hold/without', miss, 'by fps', dict(missfps))
    print(f[-7:-5],'holds', sum(hold), 'by fps', {k:sum(1 for i in range(len(S)) if hold[i] and fps[S[i]['clip']]==k) for k in (25,30)})
