"""Render a looping Aero landscape with a fixed global palette."""
from pathlib import Path
from PIL import Image,ImageDraw,ImageFilter
import numpy as np
from math import sin,cos,pi
out=Path(__file__).resolve().parents[1]
W,H=800,500
rng=np.random.default_rng(814)
y,x=np.mgrid[:H,:W].astype('f')
def color(a):return np.array(a,'f')
def mix(a,b,k):
    k=np.clip(k,0,1)[...,None]
    return a+(b-a)*k
def img(a):return Image.fromarray(np.clip(a,0,255).astype('uint8'))
def noise(s):
    return np.asarray(Image.fromarray(rng.standard_normal((s,2*s)).astype('f')).resize((W,H),Image.Resampling.BICUBIC))
cloud=sum(noise(5*2**i)*.56**i for i in range(6))
sky=mix(color([13,156,244]),color([228,255,255]),y/295)
sky=mix(sky,color([255,255,255]),(cloud+.16+np.sin(x/70)*.55)*.76*np.clip((y-38)/95,0,1))
r=np.hypot(x-480,y-127)
sky+=np.exp(-r[...,None]/56)*color([205,141,83])
sky+=np.exp(-r[...,None]/7)*135
for i in range(3):
    h=274+i*8+9*np.sin(x*.03+i)+4*noise(13)+1.2*noise(90)
    sky=mix(sky,color([148-i*24,211-i*7,218-i*15]),y-h)
base=img(sky)
d=ImageDraw.Draw(base,'RGBA')
for i in range(74):
    X=int(rng.normal(444,54)); w=int(rng.integers(5,22)); Y=int(294-rng.uniform(14,108)*np.exp(-abs(X-445)/125))
    d.rounded_rectangle((X,Y,X+w,306),radius=w//3,fill=(107,188,212),outline=(231,255,255))
    for j in range(1,w):
        d.line((X+j,Y+4,X+j,305),fill=(242,255,255,int(166*(j/w)**2)))
    for j in range(Y+6,302,4):d.line((X+1,j,X+w-1,j),fill=(14,126,185,90))
    if i%4==0:d.line((X+w//2,Y-13,X+w//2,Y),fill=(97,178,205))
for X,Y,R in [(323,231,39),(367,250,27),(522,218,49)]:
    d.polygon([(X-3,310),(X-1,Y),(X+1,Y),(X+4,310)],fill=(246,255,255),outline=(166,211,222))
a=np.asarray(base).astype('f')
grain=rng.normal(size=x.shape).astype('f')
for i in range(3):
    h=300+18*i+22*np.sin(x*.009+i*2)+11*np.cos(x*.014+i)
    k=y-h
    hill=mix(color([198,242,51]),color([36,161,39]),k/62)
    hill+=((grain*8+noise(24)*5)+18*np.sin(x*.024+i))[...,None]
    a=mix(a,hill,k+grain*.7)
water=337+14*np.cos(x*.012)
pool=mix(color([86,220,232]),color([0,151,226]),(y-338)/140)
pool+=(noise(130)*9+np.sin(y*1.6+noise(23))*10)[...,None]
a=mix(a,pool,y-water)
fore=446-83*np.cos(x*.0069)+20*np.sin(x*.013)
fore=np.minimum(fore,482-125*np.exp(-((x-838)/138)**2))
a=mix(a,mix(color([177,234,32]),color([60,172,18]),(y-fore)/70)+grain[...,None]*12,y-fore)
base=img(a)
d=ImageDraw.Draw(base,'RGBA')
for i in range(10500):
    X=int(rng.integers(W));Y=int(rng.uniform(fore[0,X],530));l=int(rng.uniform(3,19))
    d.line((X,Y,X+int(rng.normal(-3,4)),Y-l),fill=(int(rng.integers(57,214)),int(rng.integers(151,251)),16,171))
for i in range(64):
    X=int(rng.integers(W));Y=int(fore[0,X]+rng.uniform(0,100));R=rng.uniform(1,5)
    for j in range(9):
        u=X+R*cos(j*.698);v=Y+R*sin(j*.698)
        d.ellipse((u-R*.5,v-R*.5,u+R*.5,v+R*.5),fill='white')
    d.ellipse((X-R*.65,Y-R*.65,X+R*.65,Y+R*.65),fill='#ffbb00')
base=Image.blend(base,Image.new('RGB',(W,H),'#eaffff'),.13)
# Fresnel edges, reflected horizon, and glossy specular spots.
def bubble(R):
    v,u=np.mgrid[-R:R+1,-R:R+1].astype('f')/R
    r=np.hypot(u,v);z=np.sqrt(np.clip(1-r*r,0,1))
    edge=(1-z)**1.6
    gl=np.exp(-((u+.32)**2/.125+(v+.62-.39*u*u)**2/.009))*1.6
    gl+=np.exp(-((u+.57)**2+(v+.40)**2)/.005)*2
    gl+=np.exp(-((r-.85)**2/.002))*np.clip(v,0,1)
    col=mix(color([0,147,229]),color([160,255,64]),np.exp(-((v-.52)/.19)**2))
    col=mix(col,color([255,255,255]),gl+edge)
    alpha=np.clip(.15+edge+gl+.15*np.abs(v),0,1)*np.clip((1-r)*R,0,1)
    b=img(col);b.putalpha(Image.fromarray((alpha*255).astype('uint8')))
    return b
balls=[(X,Y,R,bubble(R)) for X,Y,R in [(645,122,57),(754,154,26),(513,148,22),(573,92,13),(403,160,29),(475,326,15),(370,363,33),(310,301,16),(460,362,7),(570,122,8),(723,93,12)]]
spark=[(int(rng.integers(250,780)),int(rng.integers(97,407)),rng.random()*6.28) for _ in range(72)]
ripples=[(int(rng.integers(200,720)),int(rng.integers(356,474)),rng.random()*6.28) for _ in range(400)]
def render(n):
    t=n*2*pi/144
    f=base.copy();d=ImageDraw.Draw(f,'RGBA')
    for X,Y,R in [(323,231,39),(367,250,27),(522,218,49)]:
        for j in range(3):
            q=t+2*pi*j/3
            d.polygon([(X,Y),(X+R*cos(q),Y+R*sin(q)),(X+.32*R*cos(q)-3*sin(q),Y+.32*R*sin(q)+3*cos(q))],fill='white')
        d.ellipse((X-3,Y-3,X+3,Y+3),fill='#d1efff')
    for X,Y,q in ripples:
        if Y<fore[0,X]-7:
            u=X+6*cos(t*2+q)
            d.line((u,Y,u+8+6*cos(t+q),Y),fill=(255,255,255,int(88+85*sin(t*3+q))))
    for j,(X,Y,R,b) in enumerate(balls):
        f.paste(b,(round(X+7*cos(t+j)-R),round(Y+11*sin(t+j*.84)-R)),b)
    for X,Y,q in spark:
        r=5*max(0,sin(2*t+q))**14
        if r>1:
            d.line((X-r,Y,X+r,Y),fill='white');d.line((X,Y-1.6*r,X,Y+1.6*r),fill='white')
    return f
render(0).save(out/'target/aero-preview.png')
pal=Image.fromarray(np.vstack([np.asarray(render(i))[::3,::3] for i in range(0,144,12)])).quantize(256)
frames=[render(i).quantize(palette=pal,dither=Image.Dither.NONE) for i in range(144)]
frames[0].save(out/'assets/Aero.gif',save_all=True,append_images=frames[1:],loop=0,duration=[30,30,40]*48,optimize=False)
