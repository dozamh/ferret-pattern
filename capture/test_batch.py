"""Integration checks for mixed calibrations and portable multi-image sessions."""
import os
os.environ['QT_QPA_PLATFORM']='offscreen'
from pathlib import Path
import json,sys,tempfile,zipfile
from xml.etree import ElementTree as ET
import numpy as np
import capture as c
import batch
import engine as e
from PySide6.QtGui import QFontDatabase
from PySide6.QtTest import QTest
app=c.QApplication([])
for f in ('segoeui','segoeuib'):
    if Path('C:/Windows/Fonts/'+f+'.ttf').exists():QFontDatabase.addApplicationFont('C:/Windows/Fonts/'+f+'.ttf')
app.setStyle('Fusion');app.setStyleSheet(c.STYLE)
w=c.Window();w.confirm=lambda msg: True;w.ask_keep=lambda *a:'drop'
def fail(msg):raise AssertionError(msg)
w.warn=fail;w.show();app.processEvents()
assert not w.photos and not w.exportbtn.isEnabled()
assert not any(b.text()=='Sample' for b in w.findChildren(c.QPushButton))
with tempfile.TemporaryDirectory() as d:
    td=Path(d)
    marker=td/'Mat.jpg'
    # A second photograph, no markers, with one exactly known rectangle at 2 px/mm.
    plain=td/'Panel.png'
    a=np.full((620,1000,3),40,np.uint8)
    a[160:401,330:731]=215
    assert e.cv.imwrite(str(marker),e.demo())
    assert e.cv.imwrite(str(plain),a)
    def choose(*args):return [str(marker),str(plain)],''
    c.QFileDialog.getOpenFileNames=choose
    w.openbtn.click();app.processEvents()
    assert len(w.photos)==2 and w.active==0 and len(w.shapes)==4
    assert w.cal['mode']==0
    w.name.setText('Cheek & ear');w.rename()
    w.area.setValue(7);w.eps.setValue(1.6)
    w.selector.setCurrentIndex(1)
    assert w.active==1 and w.raw and not w.cal
    w.mode.setCurrentIndex(3);w.w.setValue(200);w.picks=[[330,160]]
    w.selector.setCurrentIndex(0)
    assert w.shapes[0]['name']=='Cheek & ear' and w.settings()==[0,42,7,1.6]
    w.back();assert w.shapes[0]['name']=='Piece 01'
    w.back(True);assert w.shapes[0]['name']=='Cheek & ear'
    warnings=[];w.warn=warnings.append
    w.export()
    assert warnings and w.active==1 and w.picks==[[330,160]]
    w.warn=fail
    path=td/'Project.fscan'
    c.QFileDialog.getSaveFileName=lambda *args:(str(path),'')
    w.save()
    assert not w.dirty
    w.load(str(path))
    assert w.raw and w.picks==[[330,160]] and w.w.value()==200 and w.active==1
    w.picks.append([730,160]);w.apply()
    assert len(w.shapes)==1 and w.cal['mode']==3
    assert np.allclose(np.ptp(w.shapes[0]['points'],axis=0),[200,120],atol=1.0)
    w.save();w.load(str(path))
    assert w.photos[0].data['pieces'][0]['name']=='Cheek & ear'
    assert w.photos[1].data['cal']['width']==200 and w.cal['mode']==3
    if len(sys.argv)>1:
        w.load(sys.argv[1])
        assert len(w.photos)==3 and len(w.shapes)==8 and w.cal['mode']==4
        app.processEvents()
        w.grab().save('../multi.png')
        w.save();w.load(str(path));assert w.active==2
    expected=13 if len(sys.argv)>1 else 5
    n=len(w.photos)
    for i in range(n):
        w.selector.setCurrentIndex(i);assert w.active==i
        assert w.cal['mode']==[0,3,4][i]
    for ext in ('svg','dxf','json'):
        path=td/f'all.{ext}'
        w.export()
        text=path.read_text(encoding='utf-8')
        if ext=='svg':
            doc=ET.fromstring(text)
            assert len(doc[0])==n and len([p for p in doc.iter('{http://www.w3.org/2000/svg}path') if p.get('id').startswith('piece-')])==expected
            assert doc.get('width').endswith('mm')
        if ext=='dxf':
            assert text.count('LWPOLYLINE')==expected and 'PHOTO_02' in text
        if ext=='json':
            allpieces=json.loads(text)['outlines']
            assert len(allpieces)==expected
            right=-20
            for j,photo in enumerate(w.photos):
                group=[p for p in allpieces if p['photo']==j+1]
                xy=np.vstack([g['points'] for g in group])
                assert np.isclose(xy[:,0].min()-right,20);right=xy[:,0].max()
                for item,g in zip(photo.data['pieces'],group):
                    assert np.allclose(np.diff(item['points'],axis=0),np.diff(g['points'],axis=0))
    for _ in range(n):w.dropbtn.click()
    assert w.src is None and not w.photos and not w.exportbtn.isEnabled()
    if len(sys.argv)>2:
        w.load(sys.argv[2])
        assert len(w.photos)==1 and len(w.shapes)==8
    print('PASS',n,'independent photos and',expected,'combined pieces. Tested partial calibration, undo, removal, session restore, SVG groups, DXF layers, mm geometry.')

