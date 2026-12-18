"""Looping luminance masks for glass controls, waves, glints and section lights."""
from pathlib import Path
import numpy as np
from PIL import Image
frames=[]
for n in range(60):
    t=n*np.pi/30
    def mask(w,h,kind):
        y,x=np.mgrid[:h,:w].astype('f')
        x=(x+.5)/w; y=(y+.5)/h
        def glow(a,s):return np.exp(-(a/s)**2)
        def band(a,s):return glow(np.sin(np.pi*a),s)
        if kind==0:
            z=band(x-.19*y-t/6.283,.42)
            v=(.35*glow(y-.18,.2)+.55*z+.18*glow(y-.89,.08))*np.clip(1-((x-.5)*2)**8-((y-.5)*2)**6,0,1)
        elif kind==1:
            v=.48*band(x+.12*np.sin(4*y+t)-t/6.283,.95)
            for i in range(5):
                d=y-.68-.17*np.sin(6*x+t+i*.21)-.09*np.cos(10*x-t)
                v+=.16*glow(d,.03+i*.01)
        elif kind==2:
            v=.43*band(.56*x-y+t/6.283,.7)
            for i in range(7):
                v+=.19*glow(x-.74-.17*np.cos(y*5+t+.11*i)-.07*np.sin(14*y-t),.045)
        else:
            v=.75*glow(x-.77-.15*np.sin(t),.27)*glow(y-.43-.24*np.cos(t),.32)
            for i in range(15):
                a=x-(.5+.43*np.sin(i*7)+.025*np.sin(i+t))
                b=y-(.5+.39*np.cos(i*13)+.04*np.cos(3*i+t))
                v+=glow(a,.013)*glow(b,.024)*(.5+.5*np.cos(t+i*4))
        return np.uint8(np.clip(v,0,1)*255)
    a=np.zeros((192,240),dtype='uint8')
    a[:48,:96]=mask(96,48,0)
    a[48:88,:240]=mask(240,40,1)
    a[90:,:64]=mask(64,102,2)
    a[90:,66:]=mask(174,102,3)
    frames.append(Image.fromarray(a))
frames[0].save(Path(__file__).resolve().parents[1]/'assets/Glass.gif',save_all=True,append_images=frames[1:],loop=0,duration=[30,30,40]*20,optimize=False)
