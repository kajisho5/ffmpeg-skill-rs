import cv2, numpy as np, sys
import os; n=sys.argv[1]; out=os.environ.get('OUT',n); x0,y0,x1,y1=[float(v) for v in sys.argv[2:6]]
im=cv2.imread(n+'.png'); H,W=im.shape[:2]; k=1664/H; s=cv2.resize(im,(2496,1664),interpolation=cv2.INTER_AREA); h,w=s.shape[:2]
hsv=cv2.cvtColor(s,cv2.COLOR_BGR2HSV); m=np.full((h,w),cv2.GC_BGD,np.uint8); X0,Y0,X1,Y1=[int(v) for v in (x0*w,y0*h,x1*w,y1*h)]
m[Y0:Y1,X0:X1]=cv2.GC_PR_BGD
box=np.zeros((h,w),bool); box[Y0:Y1,X0:X1]=True
coat=(hsv[...,0]>14)&(hsv[...,0]<32)&(hsv[...,1]>130)&(hsv[...,2]>60)&box
yy=np.arange(h)[:,None]*np.ones((1,w)); coat&=(yy<Y0+(Y1-Y0)*0.62)
coat=cv2.morphologyEx(coat.astype(np.uint8),cv2.MORPH_OPEN,np.ones((5,5),np.uint8)); c,l,st,_=cv2.connectedComponentsWithStats(coat); coat=(l==1+np.argmax(st[1:,4]))
m[box&(cv2.dilate(coat.astype(np.uint8),np.ones((9,9)))>0)]=cv2.GC_PR_FGD; m[coat]=cv2.GC_FGD
for a in sys.argv[6:]:                                   # hints: a line of sure man, x,y,x,y,width in the 960 picture
    if a[0]=='b': continue
    q=[float(v) for v in a.split(',')]; f=w/960; cv2.line(m,(int(q[0]*f),int(q[1]*f)),(int(q[2]*f),int(q[3]*f)),int(cv2.GC_FGD),int(q[4]*f))
pr=(m==cv2.GC_FGD).astype(np.uint8); near=cv2.dilate(pr,np.ones((61,61)))>0; m[(m==cv2.GC_PR_BGD)&near]=cv2.GC_PR_FGD
for a in sys.argv[6:]:                                   # and sure ground: b,x,y,x,y,width
    if a[0]=='b': q=[float(v) for v in a[2:].split(',')]; f=w/960; cv2.line(m,(int(q[0]*f),int(q[1]*f)),(int(q[2]*f),int(q[3]*f)),int(cv2.GC_BGD),int(q[4]*f))
crop=(slice(max(0,Y0-60),min(h,Y1+40)),slice(max(0,X0-120),min(w,X1+120))); sm=m[crop].copy(); cv2.grabCut(s[crop],sm,None,np.zeros((1,65)),np.zeros((1,65)),7,cv2.GC_INIT_WITH_MASK)
a=np.zeros((h,w),np.uint8); a[crop]=((sm==1)|(sm==3)).astype(np.uint8)
c,l,st,_=cv2.connectedComponentsWithStats(a); a=(l==1+np.argmax(st[1:,4])).astype(np.uint8); a=cv2.morphologyEx(a,cv2.MORPH_OPEN,cv2.getStructuringElement(cv2.MORPH_ELLIPSE,(5,5)))
c,l,st,_=cv2.connectedComponentsWithStats(1-a)
for i in range(1,c):
    if st[i,4]<1500: a[l==i]=1
soft=cv2.GaussianBlur(cv2.erode(a,np.ones((3,3))).astype(np.float32),(0,0),1.1); cv2.imwrite(out+'_matte.png',(soft*255).astype(np.uint8))
v=s*soft[...,None]+np.array([255,0,255])*(1-soft[...,None]); cv2.imwrite(out+'_cut.png',v[max(0,Y0-40):Y1+20,max(0,X0-60):X1+60].astype(np.uint8))
