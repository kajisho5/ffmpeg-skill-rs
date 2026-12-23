import array,json,math
FPS=60
def env(name,rate,attack,release):
    a=array.array('f'); a.frombytes(open(name+'.raw','rb').read()); n=int(90*FPS); hop=rate/FPS; win=int(rate*0.03); out=[]
    for i in range(n):
        c=int(i*hop); s=a[max(0,c-win//2):c+win//2] or [0.0]; out.append(math.sqrt(sum(x*x for x in s)/len(s)))
    top=sorted(out)[int(len(out)*0.985)] or 1; y=0; r=[]
    for v in out:
        v=min(1.0,v/top); k=attack if v>y else release; y+= (v-y)*k; r.append(round(y,3))
    return r
d={'fps':FPS,'low':env('low',6000,0.75,0.2),'mid':env('mid',12000,0.7,0.35),'high':env('high',48000,0.8,0.3),'all':env('all',12000,0.6,0.25)}
json.dump(d,open('../tex/music.json','w'),separators=(',',':'))
BAR=60/140*4
for b in range(0,53,1):
    i=int(b*BAR*FPS); j=int((b+1)*BAR*FPS); f=lambda k: sum(d[k][i:j])/max(1,len(d[k][i:j]))
    if b in (0,4,8,12,15,16,17,20,23,24,28,32,36,39,40,44,47,48,50,52): print(b, *(f'{k} {f(k):.2f}' for k in ('low','mid','high','all')))
