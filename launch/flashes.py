"""flashes.py DIR FROM TO: the most flashes in any one second. A flash is a rise and a fall of a tenth of full light or more, where
the darker side is under 0.8, over a quarter of the picture (as WCAG 2.3.1 counts them; three a second is the most)."""
import subprocess, sys
d,s,e=sys.argv[1],float(sys.argv[2]),float(sys.argv[3]); a,n=round(s*60),round((e-s)*60); G=8
r=subprocess.run(["ffmpeg","-v","error","-framerate","60","-start_number",str(a),"-i",d+"/%05d.jpg","-frames:v",str(n),"-vf",f"scale={G}:{G}:flags=area,format=gray","-f","rawvideo","-"],capture_output=True).stdout
N=len(r)//(G*G); lin=[((v/255)**2.2) for v in range(256)]
cells=[[lin[r[i*G*G+c]] for i in range(N)] for c in range(G*G)]
# each cell's swings of a tenth or more: (when, up or down)
turns=[[] for _ in range(N)]
for c,x in enumerate(cells):
    lo=hi=x[0]; way=0
    for i,v in enumerate(x):
        if way>=0 and v>hi: hi=v
        if way<=0 and v<lo: lo=v
        if way!=1 and v-lo>=0.1 and lo<0.8: turns[i].append((c,1)); way=1; hi=v
        elif way!=-1 and hi-v>=0.1 and v<0.8: turns[i].append((c,-1)); way=-1; lo=v
# how often a quarter of the picture goes up and down again within one second
per=[[0]*N for _ in range(G*G)]
for i,x in enumerate(turns):
    for c,_ in x: per[c][i]+=1
best=(0,0); by={}
run=[sum(p[:60]) for p in per]
for i in range(max(1,N-59)):
    k=sorted((v/2 for v in run),reverse=True)[G*G//4-1]
    best=max(best,(k,-i)); sec=int(s+i/60); by[sec]=max(by.get(sec,0),k)
    for c in range(G*G):
        run[c]-=per[c][i]; run[c]+=per[c][i+60] if i+60<N else 0
print(f"{d} {s:g}-{e:g}: at most {best[0]:g} flashes in a second, from {s-best[1]/60:.2f}   "+' '.join(f"{k}s:{v:g}" for k,v in by.items()))
