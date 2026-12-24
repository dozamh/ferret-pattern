"""Offscreen mark review and export smoke tests."""
import os,sys,json,tempfile
os.environ['QT_QPA_PLATFORM']='offscreen'
import capture as c
import engine as e
import batch,ink
import numpy as np
from pathlib import Path
from xml.etree import ElementTree as ET
from PySide6.QtTest import QTest
from PySide6.QtGui import QFontDatabase
from PySide6.QtCore import Qt

app=c.QApplication([])
for f in ('segoeui','segoeuib'):
    if Path('C:/Windows/Fonts/'+f+'.ttf').exists():QFontDatabase.addApplicationFont('C:/Windows/Fonts/'+f+'.ttf')
app.setStyle('Fusion');app.setStyleSheet(c.STYLE)
w=c.Window();w.confirm=lambda msg:True;w.ask_keep=lambda *a:'drop'
def fail(msg):raise AssertionError(msg)
w.warn=fail;w.show();app.processEvents()
def paint(name):
    app.processEvents();w.grab().save(name)
def drag(a,b):
    x,y=[c.q(w.view.pos(pt)).toPoint() for pt in (a,b)]
    QTest.mousePress(w.view,Qt.LeftButton,Qt.NoModifier,x)
    QTest.mouseMove(w.view,y)
    QTest.mouseRelease(w.view,Qt.LeftButton,Qt.NoModifier,y)
    app.processEvents()
if len(sys.argv)>1:
    w.load(sys.argv[1]);w.tabs.setCurrentIndex(2);app.processEvents()
    print('real proposals',[(i+1,[m['kind'] for m in s.get('marks',[])]) for i,s in enumerate(w.shapes)])
    assert sum(m['kind']=='fur' for _,m in w.iter_marks())>=4
    assert any(m['kind']=='tick' for _,m in w.iter_marks())
    if len(sys.argv)>2:
        paint('preview.png')
        c.QFileDialog.getSaveFileName=lambda *args:(sys.argv[2],'')
        w.save()
    w.mark_list.setCurrentRow(0);w.keep_btn.click()
w.new(e.demo(),'Demo');w.tabs.setCurrentIndex(2);app.processEvents()
assert w.mark_mode()
print('demo arrows',[(i,m['points']) for (i,j),m in w.iter_marks() if m['kind']=='fur'])
assert sum(m['kind']=='fur' for _,m in w.iter_marks())==4
# nobody checked them yet, and still they all go along
assert sum(m['kind']=='fur' and not m['accepted'] for piece in json.loads(e.export_data(w.shapes,'json'))['outlines'] for m in piece.get('marks',[]))==4
w.mark_list.setCurrentRow(0)
old=w.current_mark()['points'][:];w.reverse_btn.click()
assert w.current_mark()['points']==old[::-1] and w.current_mark()['accepted']
w.back();assert w.current_mark()['points']==old and not w.current_mark()['accepted']
w.back(True);assert w.current_mark()['points']==old[::-1]
w.delete_btn.click();assert len(w.keys)==3
w.draw_buttons['fur'].click();drag([460,125],[615,125])
assert w.current_mark()['kind']=='fur' and w.current_mark()['accepted']
drag(w.current_mark()['points'][1],[594,140])
assert np.allclose(w.current_mark()['points'][1],[594,140],atol=1.4)
w.draw_buttons['tick'].click();drag([455,100],[455,114])
assert w.current_mark()['kind']=='tick'
w.code.setText('A1');w.finish_code()
assert w.current_mark()['label']=='A1'
w.remember()
with tempfile.TemporaryDirectory() as td:
    path=str(Path(td)/'marks.fscan')
    c.QFileDialog.getSaveFileName=lambda *args:(path,'')
    w.save();w.load(path)
    assert sum(m['accepted'] for _,m in w.iter_marks())==2
    w.tabs.setCurrentIndex(2);assert len(w.keys)==5
    w.remember()
    pieces=batch.combined(w.photos)
    for ext in ('svg','dxf','json'):
        path=str(Path(td)/('marks.'+ext))
        w.export()
        text=Path(path).read_text(encoding='utf-8')
        if ext=='svg':
            ET.fromstring(text)
            assert 'data-label="A1"' in text and 'data-kind="fur"' in text
        if ext=='dxf':assert 'MATCH_MARKS' in text and 'FUR_DIRECTION' in text and 'A1' in text
        if ext=='json':
            allpieces=json.loads(text)['outlines']
            marks=[m for s in allpieces for m in s.get('marks',[])]
            assert len(marks)==sum(len(s.get('marks',[])) for p in w.photos for s in p.data['pieces'])>=5
            p=next(p for p in allpieces if any(m.get('label')=='A1' for m in p.get('marks',[])))
            orig=w.shapes[1]
            # (another photo beside it moves a piece and its marks together)
            last=lambda q:next(m for m in q['marks'] if m.get('label')=='A1')
            assert np.allclose(np.subtract(last(p)['points'][0],p['points'][0]),
                               np.subtract(last(orig)['points'][0],orig['points'][0]))
    w.mark_action('photo')
    assert all(m['accepted'] for _,m in w.iter_marks())
    w.rescan();assert sum(m['accepted'] for _,m in w.iter_marks())==5
print('PASS: marks, gestures, accepting, deleting, direction reversal, labels, undo, session, SVG, DXF, JSON.')


for width in (3,5,7):
    for angle in range(0,360,45):
        im=np.full((420,420,3),165,np.uint8)
        axis=np.array([np.cos(np.radians(angle)),np.sin(np.radians(angle))])
        tail,tip=np.int32([210-105*axis,210+105*axis])
        e.cv.arrowedLine(im,tail,tip,(28,28,28),width,e.cv.LINE_AA,tipLength=.22)
        e.cv.line(im,(160,10),(160,39),(30,30,30),4)
        sh=dict(points=[[5,5],[135,5],[135,135],[5,135]])
        ink.suggest(im,3,[sh])
        assert any(m['kind']=='tick' for m in sh['marks'])
        assert any(m['kind']=='fur' and np.dot(axis,np.subtract(*m['points'][::-1]))>60 for m in sh['marks'])
print('PASS: synthetic pen strokes at eight orientations, three widths.')

