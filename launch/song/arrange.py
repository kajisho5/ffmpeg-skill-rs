"""The song in the order the film needs: its bars 0-8, 16-32, 8-16, 32-end. Every piece begins just before its first beat."""
import array,math,subprocess
sr=48000; BAR=60/140*4
def pcm(af='anull'):
    a=array.array('f'); a.frombytes(subprocess.run(['ffmpeg','-v','error','-i','song.wav','-af',af,'-f','f32le','-'],capture_output=True).stdout); return a
full=pcm(); dull=pcm('lowpass=f=360:p=2,lowpass=f=420:p=2,volume=1.5dB')
out=array.array('f',bytes(4*2*int(90*sr)))
def lay(src,a,b,at,fi=0.003,fo=0.010,gain=lambda t:1.0):
    i0=int(round(a*sr)); n=int(round((b-a)*sr)); o0=int(round(at*sr)); L=len(src)//2
    for k in range(n):
        if i0+k>=L or o0+k>=len(out)//2: break
        if o0+k<0: continue
        t=k/sr; g=min(1.0,t/fi if fi else 1.0,(n-k)/sr/fo if fo else 1.0)*gain(t)
        if g<=0: continue
        out[2*(o0+k)]+=src[2*(i0+k)]*g; out[2*(o0+k)+1]+=src[2*(i0+k)+1]*g
# the click of every first beat is at 18 to 12 ms before the bar's line: cut just before it, and put it on the film's line
E=0.024; S=0.014
lay(full,0.0,8*BAR-E,S,fo=0.004)
lay(full,16*BAR-E,32*BAR-E,8*BAR-E+S,fi=0.001,fo=0.004)
# while the command is typed the band plays next door; the door opens as the clip comes out (bar 25.75)
open_at=1.75*BAR+E-S; w=0.16
o=lambda t: max(0.0,min(1.0,(t-(open_at-w))/w))
lay(full,8*BAR-E,16*BAR-E,24*BAR-E+S,fi=0.001,fo=0.004,gain=lambda t:math.sin(o(t)*math.pi/2))
lay(dull,8*BAR-E,8*BAR-E+open_at+0.02,24*BAR-E+S,fi=0.001,fo=0.004,gain=lambda t:math.cos(o(t)*math.pi/2))
lay(full,32*BAR-E,90.0,32*BAR-E+S,fi=0.001,fo=0.05)
top=max(abs(x) for x in out); print('peak',round(20*math.log10(top),2))
p=subprocess.run(['ffmpeg','-v','error','-y','-f','f32le','-ar',str(sr),'-ac','2','-i','-','-c:a','pcm_s24le','arranged.wav'],input=out.tobytes()); print(p.returncode)
