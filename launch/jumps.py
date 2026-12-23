"""jumps.py FILE_OR_DIR FROM [compare]: how much the brightness of the whole picture changes from one frame to the next."""
import subprocess, sys, os
def means(src, start=None, n=None):
    a=["-framerate","60","-start_number",str(start),"-i",src+"/%05d.jpg"] if os.path.isdir(src) else ["-i",src]
    r=subprocess.run(["ffmpeg","-v","error",*a,*(["-frames:v",str(n)] if n else []),"-vf","scale=68:68:flags=area,format=gray","-f","rawvideo","-"],capture_output=True).stdout
    k=68*68; return [sum(r[i:i+k])/k for i in range(0,len(r)-k+1,k)]
def tell(m):
    d=[m[i]-m[i-1] for i in range(1,len(m))]
    turns=sum(1 for i in range(1,len(d)) if d[i]*d[i-1]<0 and min(abs(d[i]),abs(d[i-1]))>6)
    return f"mean {sum(m)/len(m):5.1f}  jumps over 9: {sum(abs(x)>9 for x in d):3}  there and back: {turns:3}  largest {max(map(abs,d)):5.1f}"
if __name__=="__main__":
    s,e=float(sys.argv[2]),float(sys.argv[3]); a,n=round(s*60),round((e-s)*60)
    print("before",tell(means("frames",a,n))); print("after ",tell(means(sys.argv[1],a,n)))
