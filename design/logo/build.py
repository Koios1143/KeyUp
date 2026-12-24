"""從 mark.py 的幾何產生所有圖示。用法：python build.py（需要 Pillow 與 Microsoft Edge）。"""
import subprocess,tempfile,pathlib,io,struct
from PIL import Image
import mark as m
ROOT=pathlib.Path(__file__).resolve().parents[2];HERE=pathlib.Path(__file__).parent
EDGE=r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
WEB=ROOT/'web/public';APP=ROOT/'apps/desktop/src-tauri/icons'
def render(svg,n=1024):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        t=pathlib.Path(t);(t/'a.html').write_text(f'<style>body{{margin:0}}svg{{display:block;width:{n}px;height:{n}px}}</style>{svg}',encoding='utf8')
        subprocess.run([EDGE,'--headless=new','--disable-gpu','--hide-scrollbars','--force-device-scale-factor=1','--default-background-color=00000000',f'--user-data-dir={t/"p"}',f'--window-size={n},{n+200}',f'--screenshot={t/"a.png"}',(t/'a.html').as_uri()],check=True,capture_output=True,timeout=60)
        i=Image.open(t/'a.png').convert('RGBA').crop((0,0,n,n))
        # 半透明的只有底板邊緣；統一成底板顏色，避免淺色邊線
        al=i.getchannel('A');c=Image.merge('RGB',i.split()[:3]);c.paste((11,11,13),mask=al.point(lambda v:255 if v<255 else 0));c.putalpha(al);return c
main=m.icon();small=m.icon(size=.7,rx=21)      # 24 px 以下標誌放大一點
M,S=render(main),render(small);MASK=render(m.icon(rx=0,size=.46));APPLE=render(m.icon(rx=0,size=.56))
fit=lambda i,n:i.resize((n,n),Image.LANCZOS)
at=lambda n:fit(S if n<=24 else M,n)
(WEB/'icon.svg').write_text(m.icon(size=.64)+'\n',encoding='utf8',newline='\n')
for n in(192,512): at(n).save(WEB/f'icons/icon-{n}.png',optimize=True)
fit(MASK,512).save(WEB/'icons/maskable-512.png',optimize=True);fit(APPLE,180).save(WEB/'icons/apple-touch-icon.png',optimize=True)
for f,n in(('32x32',32),('128x128',128),('128x128@2x',256),('icon',512)): at(n).save(APP/f'{f}.png',optimize=True)
sizes=(16,20,24,32,40,48,64,256);fr=[at(n) for n in sizes]
fr[-1].save(APP/'icon.ico',sizes=[(n,n) for n in sizes],append_images=fr[:-1])
# macOS 圖示四周要留白
mac=Image.new('RGBA',(1024,1024));mac.paste(fit(M,824),(100,100));mac.save(APP/'icon.icns')
(HERE/'keyup-mark.svg').write_text(m.bare('#0b0b0d')+'\n',encoding='utf8');(HERE/'keyup-mark-white.svg').write_text(m.bare('#fff')+'\n',encoding='utf8')
(HERE/'keyup-icon.svg').write_text(main+'\n',encoding='utf8')
