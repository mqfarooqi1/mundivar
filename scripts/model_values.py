"""Compare Mundivar with a separate model of arithmetic, lists, queries and units,
written from the specification, on random programs.

    python scripts/model_values.py <path to mundivar> <first seed> <last seed>

Prints a count of outcomes; anything but "ok" is a disagreement and is listed.
"""
import random,subprocess,sys,os,tempfile,math,re,json,statistics as st
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
B = os.path.abspath(sys.argv[1])
TMP=tempfile.mkdtemp()
def run(seed,text):
    p=os.path.join(TMP,f'{seed}.mdv'); open(p,'w',encoding='utf-8').write(text+'\n')
    x=subprocess.run([B,'run',p],capture_output=True,text=True,encoding='utf-8',timeout=20); return x.returncode,x.stdout,x.stderr
def lit(v):
    if isinstance(v,bool): return 'true' if v else 'false'
    if isinstance(v,str): return json.dumps(v)
    if isinstance(v,list): return '['+', '.join(map(lit,v))+']'
    if isinstance(v,dict): return '{'+', '.join(f'{k}: {lit(x)}' for k,x in v.items())+'}'
    return repr(v)
def parse(s):
    s=re.sub(r'([{,]\s*)([A-Za-z_]\w*):',r'\1"\2":',s); return json.loads(s)
def same(a,b):
    if isinstance(a,bool) or isinstance(b,bool): return a is b
    if isinstance(a,(int,float)) and isinstance(b,(int,float)): return abs(a-b)<=2e-11*max(1e-300,abs(b)) or a==b
    if isinstance(a,list) and isinstance(b,list): return len(a)==len(b) and all(map(same,a,b))
    if isinstance(a,dict) and isinstance(b,dict): return set(a)==set(b) and all(same(a[k],b[k]) for k in b)
    return a==b
def num(r): return r.choice([r.randint(-20,20),r.randint(-20,20),round(r.uniform(-9,9),2),r.randint(-10**6,10**6)])
def arith(r,d=0):
    if d>2 or r.random()<.3:
        v=num(r); return (f'({v})' if v<0 else str(v)),v
    k=r.choice(['+','-','*','/','//','%','abs','min','max','floor','ceil','neg','if','cmp','sum','mean','round2'])
    a,x=arith(r,d+1); b,y=arith(r,d+1)
    if k in '+-*': return f'({a} {k} {b})',{'+':x+y,'-':x-y,'*':x*y}[k]
    if k in('/','//','%'):
        if y==0: return a,x
        if k=='/': return f'({a} / {b})',x/y
        if k=='//':
            return f'({a} // {b})',(x//y if isinstance(x,int) and isinstance(y,int) else math.floor(x/y))
        return f'({a} % {b})',(x%y if isinstance(x,int) and isinstance(y,int) else x-y*math.floor(x/y))
    if k=='abs': return f'abs({a})',abs(x)
    if k in('min','max'): return f'{k}({a}, {b})',(min if k=='min' else max)(x,y)
    if k in('floor','ceil'): return f'{k}({a})',getattr(math,k)(x)
    if k=='neg': return f'(-{a})',-x
    if k=='if': return f'(if {a} < {b} then {a} else {b})',x if x<y else y
    if k=='cmp': return f'(if {a} >= {b} and not ({a} == {b}) then 1 else 0)',int(x>=y and x!=y)
    if k=='sum': return f'sum([{a}, {b}, 1])',x+y+1
    if k=='mean': return f'mean([{a}, {b}])',(x+y)/2
    if abs(x*100-math.floor(x*100)-.5)<1e-6 or abs(x)>1e10: return a,x
    return f'round({a}, 2)',round(x,2)
def query(r):
    rows=[dict(k=r.choice('abc'),j=r.choice('xy'),n=r.randint(0,6),q=round(r.uniform(-5,5),1)) for _ in range(r.randint(0,12))]
    q='from data'; out=[dict(x) for x in rows]
    if r.random()<.6:
        c=r.choice([('n > 2',lambda x:x['n']>2),('q < 1 and k != "a"',lambda x:x['q']<1 and x['k']!='a'),('row.n == 3 or j == "x"',lambda x:x['n']==3 or x['j']=='x'),('n % 2 == 0',lambda x:x['n']%2==0)])
        q+=' where '+c[0]; out=[x for x in out if c[1](x)]
    if r.random()<.5:
        keys=r.choice([['k'],['k','j'],['j']]); g={}
        for x in out: g.setdefault(tuple(x[k] for k in keys),[]).append(x)
        q+=' group by '+', '.join(keys)+' select '+', '.join(keys)+', s = sum(n), c = len(rows), hi = max(q), m = mean(n)'
        out=[{**dict(zip(keys,kk)),'s':sum(x['n'] for x in v),'c':len(v),'hi':max(x['q'] for x in v),'m':sum(x['n'] for x in v)/len(v)} for kk,v in g.items()]; f=['s','c','hi']
    elif r.random()<.7: q+=' select k, z = n * 2 + 1, w = q'; out=[{'k':x['k'],'z':x['n']*2+1,'w':x['q']} for x in out]; f=['z','w','k']
    else: f=['n','q','k','j']
    if r.random()<.7:
        ks=r.sample(f,r.randint(1,2)); ds=[r.random()<.5 for _ in ks]
        q+=' order by '+', '.join(k+(' desc' if d else '') for k,d in zip(ks,ds))
        for k,d in list(zip(ks,ds))[::-1]: out.sort(key=lambda x:x[k],reverse=d)
    if r.random()<.5: n=r.randint(0,5); q+=f' limit {n}'; out=out[:n]
    return rows,q,out
def one(seed):
    r=random.Random(seed); L=['unit mile = 1.609344 km','unit m = 0.001 km','unit minute = 60 s','unit h = 60 minute']; want=[]
    for _ in range(12):
        s,v=arith(r)
        if abs(v)<1e15 and (v==0 or abs(v)>1e-12): L.append('show '+s); want.append((s,v))
    for i in range(6):
        d,q,o=query(r); L.append(f'data = {lit(d)}'); L.append(f'show {q}'); want.append((q+' <- '+lit(d),o))
    a=[r.randint(-9,9) for _ in range(r.randint(1,8))]
    for s,v in [(f'sort({lit(a)})',sorted(a)),(f'reverse({lit(a)})',a[::-1]),(f'map(fn(x) -> x * 2, {lit(a)})',None),(f'range({a[0]%5}, 9)',list(range(a[0]%5,9))),(f'contains({lit(a)}, 3)',3 in a),(f'len({lit(a)})',len(a)),(f'push({lit(a)}, 1)',a+[1])]:
        if v is not None: L.append('show '+s); want.append((s,v))
    x=round(r.uniform(1,99),2); y=r.randint(1,50)
    U=[(f'({x} km) in mile',x/1.609344),(f'({x} mile) in m',x*1609.344),(f'({x} [km/h]) in [m/s]',x*1000/3600),(f'({x} km / {y} minute) in [mile/h]',x/1.609344/(y/60)),(f'({x} m * {y} m) in [km^2]',x*y/1e6),(f'({x} km / {y} h * 3 h) in m',x/y*3000),(f'{x} km // 2 km',math.floor(x/2))]
    for s,v in U: L.append('show '+s); want.append((s,v))
    c,o,e=run(seed,'\n'.join(L)); got=o.rstrip('\n').split('\n')
    for (s,v),g in zip(want,got):
        mu=re.search(r' in \[?([^\]]+)\]?$',s)
        if mu and s[0]=='(':
            if not g.endswith(' '+mu[1]): return 'UNIT',f'{seed} {s}: {g}'
            g=g[:-len(mu[1])-1]
        try: p=parse(g)
        except Exception: return 'PARSE',f'{seed} {s}: {g}'
        # rounding error may cancel, so compare small results absolutely
        if not same(p,v) and not (isinstance(v,(int,float)) and isinstance(p,(int,float)) and abs(p-v)<1e-9*(1 if abs(v)<1e3 else abs(v))): return 'VALUE',f'{seed} {s[:300]}: got {g} want {lit(v)}'
    if c: return 'error',f'{seed} {e.strip().splitlines()[0]} after {len(got)}: {want[len(got) if o else 0][0][:200]}'
    return 'ok',''
if __name__=='__main__':
    with ThreadPoolExecutor(6) as e: R=list(e.map(one,range(int(sys.argv[2]),int(sys.argv[3]))))
    print(Counter(k for k,_ in R)); seen=Counter()
    for k,m in R:
        if k!='ok':
            seen[k]+=1
            if seen[k]<=6: print(k,m)
