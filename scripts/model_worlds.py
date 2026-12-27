"""Compare Mundivar with a separate model of worlds, metrics, functions, merge, compare, explain and sensitivity,
written from the specification, on random programs.

    python scripts/model_worlds.py <path to mundivar> <first seed> <last seed>

Prints a count of outcomes; anything but "ok" is a disagreement and is listed.
"""
import random,subprocess,sys,os,tempfile,math,re
from itertools import combinations
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
B = os.path.abspath(sys.argv[1])
TMP=tempfile.mkdtemp(); K=6
def src(e):
    k=e[0]
    if k=='n': return str(e[1])
    if k=='v': return e[1]
    if k=='if': return f'(if {src(e[1])} > {src(e[2])} then {src(e[3])} else {src(e[4])})'
    if k=='/': return f'({src(e[1])} / (abs({src(e[2])}) + 1))'
    if k in('min','max'): return f'{k}({src(e[1])}, {src(e[2])})'
    if k in('f','g'): return f'{k}({src(e[1])})'
    return f'({src(e[1])} {k} {src(e[2])})'
class Model:
    def __init__(s,glob,w): s.g=glob; s.w=w   # w: name -> [newest def, older, ...]
    def name(s,n,lev=0):
        c=s.w.get(n,[])
        if lev<len(c): return s.ev(c[lev],n,lev)
        if n=='t': return s.ev(METRIC,None,0)
        return s.g[n]
    def ev(s,e,me,lev):
        k=e[0]; r=lambda x:s.ev(x,me,lev)
        if k=='n': return e[1]
        if k=='v': return s.name(e[1],lev+1) if e[1]==me else s.name(e[1])
        if k=='if': return r(e[3]) if r(e[1])>r(e[2]) else r(e[4])
        if k=='/': return r(e[1])/(abs(r(e[2]))+1)
        if k=='min': return min(r(e[1]),r(e[2]))
        if k=='max': return max(r(e[1]),r(e[2]))
        if k=='f': return r(e[1])+s.g['v0']
        if k=='g': return r(e[1])*2-1
        a,b=r(e[1]),r(e[2]); return a+b if k=='+' else a-b if k=='-' else a*b
METRIC=('+',('v','v1'),('*',('v','v5'),('v','v3')))
def ex(r,i,extra,d=0):
    if d>1 or r.random()<.45:
        c=[('n',r.randint(0,9))]+[('v',f'v{j}') for j in range(i)]*2+[('v',f'v{i}')]+[('v',x) for x in extra]*2
        return r.choice(c)
    k=r.choice(['+','-','*','/','min','max','f','g','if']); m=lambda:ex(r,i,extra,d+1)
    return (k,m()) if k in 'fg' else ('if',m(),m(),m(),m()) if k=='if' else (k,m(),m())
def shap(ma,mb,g,t):
    names=set(ma)|set(mb); fac=[n for n in names if ma.get(n)!=mb.get(n) and (n[0]=='v' and True)]
    base=dict(ma)
    for n in names:
        if n[0]=='s' and n in mb: base[n]=mb[n]
    def val(S):
        w=dict(base)
        for n in S:
            if n in mb: w[n]=mb[n]
            else: w.pop(n,None)
        return Model(g,w).name(t)
    n=len(fac); out={}
    cache={}
    def v(S):
        S=frozenset(S)
        if S not in cache: cache[S]=val(S)
        return cache[S]
    for f in fac:
        o=[x for x in fac if x!=f]
        out[f]=sum(math.factorial(k)*math.factorial(n-k-1)/math.factorial(n)*(v(S+(f,))-v(S)) for k in range(n) for S in combinations(o,k))
    return out
def one(seed):
    r=random.Random(seed); g={f'v{i}':r.randint(-3,9) for i in range(K)}
    L=['fn f(x) = x + v0','fn g(x) = x * 2 - 1']+[f'{k} = {v}' for k,v in g.items()]+[f'metric t = {src(METRIC)}']
    W=[];par=[];own=[]
    for w in range(5):
        p=r.randrange(w) if w else None; par.append(p); cur={k:list(v) for k,v in W[p].items()} if w else {}
        L.append(f'world w{w}'+(f' from w{p}' if w else '')+':'); mine={}
        ex_s=[n for n in cur if n[0]=='s']
        if w==0 or r.random()<.5: mine[f's{w}']=('n',r.randint(1,9)); ex_s.append(f's{w}')
        for i in r.sample(range(K),r.randint(1,4)): mine[f'v{i}']=ex(r,i,ex_s)
        for n,e in mine.items():
            do=w>0 and e[0]=='n' and r.random()<.3
            L.append('    '+('do ' if do else '')+f'{n} = {src(e)}'); cur[n]=[e]+cur.get(n,[])
        W.append(cur); own.append(mine)
    want=[]; tail=[]
    order=[(w,n) for w in range(5) for n in [f'v{i}' for i in range(K) if f'v{i}' in W[w]]+['t']]; r.shuffle(order)
    for w,n in order: tail.append((f'show w{w}.{n}',Model(g,W[w]).name(n)))
    # merge of two siblings with no conflict
    for a in range(5):
        for b in range(a+1,5):
            if par[a] is not None and par[a]==par[b] and all(own[a][n]==own[b][n] for n in set(own[a])&set(own[b])):
                m={k:list(v) for k,v in W[a].items()}
                for n,e in own[b].items():
                    if n not in own[a]: m[n]=[e]+m.get(n,[])
                tail.append((f'show merge(w{a}, w{b}).t',Model(g,m).name('t')))
    r.shuffle(tail); a,b=r.sample(range(5),2)
    text='\n'.join(L+[c for c,_ in tail]+['print("--")',f'compare t across w{a}, w{b}','print("--")',f'explain t from w{a} to w{b}','print("--")',f'sensitivity t in w{a}'])+'\n'
    p=os.path.join(TMP,f'{seed}.mdv'); open(p,'w').write(text)
    try: x=subprocess.run([B,'run',p],capture_output=True,text=True,encoding='utf-8',timeout=20)
    except subprocess.TimeoutExpired: return 'TIMEOUT',str(seed)
    parts=x.stdout.split('\n--\n'); got=parts[0].split('\n')
    if x.returncode: 
        m=(x.stderr.strip() or x.stdout).split('\n')[0]; return 'error',f'{seed} {m}'
    for (c,v),o in zip(tail,got):
        if abs(float(o)-v)>1e-9*max(1,abs(v)): return 'VALUE',f'{seed} {c}: got {o} want {v}'
    if len(got)!=len(tail): return 'COUNT',str(seed)
    d=Model(g,W[b]).name('t')-Model(g,W[a]).name('t')
    m=re.search(r'^Change: ([+-][\d.e+-]+|none|no change)',parts[1],re.M); cg=float(m[1]) if m and m[1][0] in '+-' else 0.0
    if abs(cg-d)>1e-5*max(1,abs(d)): return 'CHANGE',f'{seed} {cg} {d} {parts[1][:300]}'
    s=shap(W[a],W[b],g,'t'); gotf={m[1]:float(m[2]) for m in re.finditer(r'^    (\w+): ([+-][\d.e+-]+) \(alone',parts[2],re.M)}
    scale=max([1]+[abs(v) for v in s.values()])
    for f in set(s)|set(gotf):
        if abs(s.get(f,0)-gotf.get(f,0))>1e-5*scale: return 'EXPLAIN',f'{seed} w{a}->w{b} {f}: got {gotf.get(f)} want {s.get(f)}'
    def leaf(e,n): return (e[0]=='v' and e[1]==n) or (e[0] not in ('v','f','g') and all(leaf(x,n) for x in e[1:] if isinstance(x,tuple)))
    def uses(e,n): return e==('v',n) or any(uses(x,n) for x in e[1:] if isinstance(x,tuple))
    def alone(n):
        for e in WA[n]:
            if not leaf(e,n): return False
            if not uses(e,n): return True
        return True
    got={m[1]:(float(m[2]),float(m[3])) for m in re.finditer(r'^    (\w+) +([-\d.e+]+) \.\. ([-\d.e+]+) ',parts[3],re.M)}
    base=Model(g,W[a]).name('t'); WA=W[a]
    for n in set(WA)|set(g):
        if n in WA and not alone(n):
            if n in got: return 'SENS-DERIVED',f'{seed} w{a} {n}'
            continue
        ends=[]
        for f in (.9,1.1):
            m=dict(WA); m[n]=[('n',Model(g,WA).name(n)*f)]; ends.append(Model(g,m).name('t'))
        sc=max(1,abs(base),*map(abs,ends))
        if n in got:
            if any(abs(x-y)>2e-5*sc for x,y in zip(got[n],ends)): return 'SENS',f'{seed} w{a} {n}: {got[n]} want {ends}'
        elif max(abs(x-base) for x in ends)>1e-9*sc: return 'SENS-MISSING',f'{seed} w{a} {n}: want {ends} base {base}'
    return 'ok',''
if __name__=='__main__':
    lo,hi=int(sys.argv[2]),int(sys.argv[3])
    with ThreadPoolExecutor(6) as e: R=list(e.map(one,range(lo,hi)))
    print(Counter(k for k,_ in R)); seen=Counter()
    for k,m in R:
        if k!='ok':
            seen[k]+=1
            if seen[k]<=4: print(k,m)
