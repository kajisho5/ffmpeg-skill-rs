import math,sys
# the row on the quay: from the finished end (near, right) to the raw end (far, left)
o=dict(H=1.5,gap=.05,dz=.11,x=1.70,z=-3.55,yaw=-.34,turn=-.085,man=-3.6)
for a in sys.argv[1:]:
    k,v=a.split('='); o[k]=float(v) if k!='row' else v
H,x,z,yaw=o['H'],o['x'],o['z'],o['yaw']; out=['man %g'%o['man']]
def put(hw,kind,hh=None,dz=None,r=.014,gap=None,off=0):
    global x,z,yaw
    hh=hh or H/2; dz=dz or o['dz']; c,s=math.cos(yaw),math.sin(yaw); cx,cz=x-c*hw+s*off,z+s*hw+c*off
    out.append('%.4f %.4f %.4f %.4f %.4f %.4f %.4f %.4f 0 %d'%(cx,hh,cz,hw,hh,dz,r,yaw,kind)); g=o['gap'] if gap is None else gap
    x-=c*(2*hw+g); z+=s*(2*hw+g); yaw+=o['turn']
for k in o.get('row','3,4,5,6,g,c.2,1,c.3,0').split(','):
    if k=='g': put(.012,-2,hh=H/2*1.12,dz=o['dz']*1.5,r=.005)
    elif k[0]=='c': put(float(k[1:]),-1)
    elif k in '3456': put(H/2*9/16,int(k))
    else: put(H/2*16/9,int(k))
for l in o.get('loose','').split('/'):
    pass
print('\n'.join(out))
