from PIL import Image, ImageDraw, ImageFont
from pathlib import Path

out = Path(__file__).resolve().parent
S = 4
N = 256
font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 135*S)
for variant in ('hud', 'wheel'):
 for mode in ('semi', 'burst', 'auto'):
     img = Image.new('RGBA', (N*S,N*S), (0,0,0,0))
     d = ImageDraw.Draw(img)
     def box(a): return tuple(round(x*S) for x in a)
     d.ellipse(box((11,11,245,245)), fill=(38,39,42,235) if variant == "hud" else (250,250,250,255))
     d.ellipse(box((18,18,238,238)), fill=(250,250,250,255))
     d.ellipse(box((26,26,230,230)), fill=(188,190,193,255) if variant == "hud" else (205,207,209,255))
     # A soft native-style highlight near the top, contained within the inner face.
     d.arc(box((34,33,222,221)), 195, 345, fill=(236,236,237,210), width=4*S)
     if mode == 'auto':
         d.text((128*S,124*S), 'A', font=font, fill=(32,33,36,255), anchor='mm', stroke_width=0)
     else:
         n = 1 if mode == 'semi' else 3
         width, gap = 29, 12
         start = 128 - (n*width+(n-1)*gap)/2
         for i in range(n):
             x = start+i*(width+gap)
             d.polygon([(round(a*S), round(b*S)) for a,b in [(x,104),(x+width/2,77),(x+width,104),(x+width,178),(x,178)]], fill=(32,33,36,255))
             d.rectangle(box((x,151,x+width,159)), fill=(188,190,193,255) if variant == "hud" else (205,207,209,255))
     img.resize((N,N), Image.Resampling.LANCZOS).save(out / f'{variant}_{mode}.png')
