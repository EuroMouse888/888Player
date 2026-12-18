"""Render three original seamless, indexed loops for the built-in skins."""
from pathlib import Path
import numpy as np
from PIL import Image
out=Path(__file__).resolve().parents[1]/"assets"
y,x=np.mgrid[:320,:512].astype('f')/320
sin,cos,exp=np.sin,np.cos,np.exp
rng=np.random.default_rng(888)
stars=rng.random((320,512))>.997
phase=rng.random(stars.shape)*6.283
def rgb(v,c):
    return v[...,None]*np.array(c,dtype='f')
def glow(v,w):
    return exp(-abs(v)/w)
def frame(i,t):
    a=(x-.86)*1.10
    b=y-.443
    star=stars*(.45+.32*sin(phase+t))
    if i==0:
        r=np.hypot(a,b)
        sky=rgb(glow(r,.32),(89,17,60))+rgb(star*(y<.56),(120,80,150))
        # Integrate the stripes over each pixel so slow motion remains continuous.
        gap=np.clip(.15+2*b,0,.5)
        cycle=(b*43-4*t/(2*np.pi)-gap/2+.5)%1-.5
        stripe=np.clip((abs(cycle)-gap/2)*320/43+.5,0,1)
        disk=np.clip((.165-r)*320+.5,0,1)*(1-(1-stripe)*np.clip((b+.055)*25,0,1))
        sky+=rgb(disk,(126,36,51))+rgb(disk*(.16-b),(20,230,0))
        h=.57+.045*sin(x*14)+.026*sin(x*37)+.012*sin(x*95)
        sky[y>h]*=.25
        sky+=rgb(glow(y-h,.003),(82,22,72))
        z=np.maximum(y-.62,0)
        wave=sin(y*330+t*2+2*sin(73*y-t)+a*8)
        sea=rgb(glow(a+.045*sin(y*240+t),.09+z*.44)*(.52+.43*wave),(165,39,75))
        sky=np.where((y>.62)[...,None],sea,sky)
        return sky+[16,9,36]
    if i==1:
        sky=rgb(star,(110,164,188))
        for j,c in enumerate([(14,128,100),(32,56,126),(33,90,75)]):
            h=.3+.13*sin(3*x+t+j)+.08*cos(6*x-t+j)+j*.09+.06*sin(x*9+t)
            d=y-h
            sky+=rgb(glow(d,np.where(d>0,.045,.17))*(.67+.12*sin(109*x+t)+.07*sin(217*x-t))*(.2+.65*x),c)
        for j in range(3):
            h=.72+.08*j+.06*sin(9*x+2*j)+.023*sin(x*34+j)+.006*sin(x*112)
            sky[y>h]*=.28
            sky+=rgb(glow(y-h,.004),(9,31,43))
        return sky+[5,16,30]
    a=(x-.811)*1.12
    b=y-.477
    u,v=.93*a-.37*b,.37*a+.93*b
    r=np.hypot(a,b)
    sky=rgb(star,(136,128,167))+rgb(glow(r-.192,.055),(45,38,103))
    sky+=rgb((r<.19)*(.28+.55*cos(v*19+t+.7*sin(u*12-t))**2),(44,32,89))
    sky+=rgb(glow(r-.19,.005)*np.clip(.6-a*3-b*3,0,1),(117,105,177))
    for j in range(5):
        R=.29+.033*j
        orbit=np.hypot(u,v*3)-R
        sky+=rgb(glow(orbit,.003)*((r>.19)|(v>0)),(65,49,101))
        q=t*(1+j%2)+j*2.7
        sky+=rgb(glow(np.hypot(u-R*cos(q),v-R/3*sin(q)),.008)*((r>.19)|(v>0)),(224,167,134))
    return sky+[12,10,27]
for i,name in enumerate(['Mirage','Fjord','Orbit']):
    if __import__("sys").argv[1:] and name not in __import__("sys").argv[1:]: continue
    frames=[Image.fromarray(np.clip(frame(i,t),0,255).astype('uint8')) for t in np.arange(144)*2*np.pi/144]
    atlas=Image.fromarray(np.vstack([np.asarray(f)[::5,::5] for f in frames]))
    pal=atlas.quantize(240 if i==0 else 128)
    frames=[f.quantize(palette=pal,dither=Image.Dither.NONE) for f in frames]
    path=out/(name+'.gif')
    frames[0].save(path,save_all=True,append_images=frames[1:],loop=0,duration=[30,30,40]*48,optimize=False)
    assert Image.open(path).n_frames==144
    print(name,path.stat().st_size)
