from PIL import Image, ImageDraw
import sys
out=sys.argv[1]; N=1024
# Violet rounded square with two linked rings (a tether). Drawn large, then scaled down.
im=Image.new('RGBA',(N,N),(0,0,0,0)); d=ImageDraw.Draw(im)
d.rounded_rectangle((32,32,N-32,N-32),radius=232,fill=(0x8F,0x82,0xFF,255))
ink=(0x0A,0x0F,0x25,255); r=196; w=88
for cx,cy in ((410,614),(614,410)):
    d.ellipse((cx-r,cy-r,cx+r,cy+r),outline=ink,width=w)
for n,f in ((32,'32x32.png'),(128,'128x128.png'),(256,'128x128@2x.png'),(512,'icon.png')):
    im.resize((n,n),Image.LANCZOS).save(f'{out}/{f}')
im.save(f'{out}/icon.ico',sizes=[(s,s) for s in (16,20,24,32,40,48,64,128,256)])
