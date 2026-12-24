"""Offscreen integration test. No project or photo files required."""
import os
os.environ['QT_QPA_PLATFORM']='offscreen'
import tempfile, json, xml.etree.ElementTree as ET
from pathlib import Path
import capture as c
import engine as e
import numpy as np
from PySide6.QtTest import QTest
from PySide6.QtCore import Qt
app=c.QApplication([])
app.setStyle('Fusion'); app.setStyleSheet(c.STYLE)
w=c.Window()
def fail(msg): raise AssertionError(msg)
w.warn=fail
w.confirm=lambda msg: True;w.ask_keep=lambda *a:'drop'
w.show();app.processEvents();app.processEvents()
assert w.src is None and not w.shapes and not w.view.pm and not w.tabs.isEnabled()
w.new(e.demo(),"Test");app.processEvents()
assert len(w.shapes)==4
p=w.shapes[1]['points']
assert np.allclose(np.ptp(p,axis=0),[220,120],atol=1)
assert not e.simple([[0,0],[2,2],[0,2],[2,0]])
for kind in ['svg','dxf','json']:
    text=e.export_data(w.shapes,kind)
    if kind=='svg':
        svg=ET.fromstring(text)
        assert svg.get('width').endswith('mm') and len([p for p in svg[0] if p.get('id','').startswith('piece-')])==4
    if kind=='dxf':assert text.count('LWPOLYLINE')==4
    if kind=='json':assert json.loads(text)['outlines']==w.shapes
def click(xy,button=Qt.LeftButton):
    QTest.mouseClick(w.view,button,Qt.NoModifier,c.q(w.view.pos(xy)).toPoint())
click([510,140]); assert w.sel==1
click([540,100]);assert len(w.shapes[1]['points'])==5
click([540,100],Qt.RightButton);assert len(w.shapes[1]['points'])==4
w.remove();assert len(w.shapes)==3
w.back();assert len(w.shapes)==4
w.choose('Trace')
for pt in [[370,270],[392,280],[376,345]]:click(pt)
w.finish();assert len(w.shapes)==5
w.name.setText('Test & test');w.rename()
w.choose('Measure');click([140,550]);click([240,550])
assert abs(c.math.dist(*w.view.measure)-100)<2
with tempfile.TemporaryDirectory() as d:
    path=str(Path(d)/'cheek.fscan')
    c.QFileDialog.getSaveFileName=lambda *args:(path,'')
    w.save(); assert Path(path).exists()
    w.remove();w.load(path)
    assert len(w.shapes)==5 and w.shapes[-1]['name']=='Test & test'
    pic=str(Path(d)/'pattern.jpg')
    e.cv.imencode('.jpg',w.src)[1].tofile(pic)
    w.load(pic)
    assert not w.raw and len(w.picks)==4 and w.cal["automatic"] and len(w.shapes)==4
    w.tabs.setCurrentIndex(0);pts=w.picks
    w.mode.setCurrentIndex(1)
    for pt in pts: click(pt)
    w.apply();assert len(w.shapes)==4
    w.choose('Sample');click([400,315]);w.run()
    assert len(w.shapes)==4
a=np.full((600,1000,3),30,np.uint8)
a[100:398,40:251]=250
a[230:431,510:811]=200
for mode,pts,width,height in [(2,[[40,100],[250,100],[250,397],[40,397]],210,297),(3,[[40,100],[250,100]],210,1)]:
    img,s,v=e.rectify(a,dict(mode=mode,width=width,height=height,points=pts))
    for method in [0,1,2]:
        shapes,n=e.detect(255-img if method==2 else img,s,v,method,40 if method==0 else 128,4,1)
        assert len(shapes)==(1 if mode==2 else 2),(mode,method,len(shapes),n)
        assert np.allclose(np.ptp(shapes[-1]['points'],axis=0),[300,200],atol=2)
print('PASS: 4 calibration modes, 3 detection methods, JPEG, SVG/DXF/JSON, editing, undo, measurement and session round trip.')


cards=np.array([[500,50],[585.6,50],[585.6,103.98],[500,103.98],
                [103.98,400],[103.98,485.6],[50,485.6],[50,400]],float)
proj=np.array([[3.4,.12,100],[.2,3.15,70],[.0001,.00031,1.]])
H,res=e.fit_cards(e.transform(cards,proj),85.6,53.98,(2200,1600))
pts=e.transform([[70,160],[470,160]],H@proj)
assert abs(np.linalg.norm(pts[1]-pts[0])-400)<.001
assert max(abs(res))<.0001
img=np.full((300,300,3),(80,100,180),np.uint8)
img[50:200,30:220]=180
assert len(e.detect(img,1,np.full(img.shape[:2],255,np.uint8),3,68,4,1)[0])==1
print('PASS: Two-card calibration, independent projected dimension and neutral-on-colour segmentation.')

