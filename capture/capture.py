"""Ferret Capture | photo to pattern, on its own or opened from Ferret Pattern."""
import sys, math, traceback, copy, zipfile, os
from pathlib import Path
import numpy as np
import cv2 as cv
from PySide6.QtCore import Qt,QPointF,QRectF,QTimer,QByteArray
from PySide6.QtGui import QLinearGradient,QColor,QPen,QPainter,QPolygonF,QPixmap,QImage,QKeySequence,QShortcut,QIcon
from PySide6.QtWidgets import (QApplication,QWidget,QVBoxLayout,QHBoxLayout,QLabel,QPushButton,QComboBox,
    QDoubleSpinBox,QSpinBox,QFormLayout,QListWidget,QLineEdit,QFileDialog,QMessageBox,QScrollArea,
    QTabWidget,QCheckBox,QFrame,QSizePolicy)
import engine as e
import batch,ink,link
from mark_editor import MarkEditor
from PySide6.QtWidgets import QProgressDialog
import json

ACC='#ffa000'
TEAL='#98caff'
L=Qt.LeftButton
R=Qt.RightButton
M=Qt.MiddleButton
def arr(p): return np.array([p.x(),p.y()])
def q(p): return QPointF(*map(float,p))
def label(t,style=''):
    w=QLabel(t); w.setWordWrap(True)
    if style: w.setObjectName(style)
    return w
def button(t,fn,style=''):
    b=QPushButton(t); b.setCursor(Qt.PointingHandCursor)
    b.clicked.connect(lambda checked=False:fn())
    if style: b.setObjectName(style)
    return b
def row(*items):
    h=QHBoxLayout(); h.setSpacing(6)
    for i in items:
        if i is None: h.addStretch()
        else: h.addWidget(i)
    return h
def spin(v,lo,hi,suffix='',dec=1):
    s=QDoubleSpinBox() if dec else QSpinBox()
    if dec: s.setDecimals(dec)
    s.setRange(lo,hi); s.setValue(v); s.setSuffix(suffix)
    s.setKeyboardTracking(False)
    return s

class View(QWidget):
    def __init__(self,app):
        super().__init__(); self.a=app
        self.setMouseTracking(True); self.setMinimumSize(360,260)
        self.setFocusPolicy(Qt.StrongFocus)
        self.pm=None; self.drag=None; self.pan=None; self.mouse=np.zeros(2)
        self.draft=[]; self.measure=[]; self.zoom=1; self.off=np.zeros(2); self.unit=1
    def show_image(self,img,unit):
        img=np.ascontiguousarray(img)
        self.pm=QPixmap.fromImage(QImage(img.data,img.shape[1],img.shape[0],img.strides[0],QImage.Format_BGR888))
        self.unit=unit; self.drag=None; self.pan=None; self.draft=[]; self.measure=[]
        self.fit()
    def fit(self):
        if self.pm is None:return
        self.zoom=min((self.width()-36)/self.pm.width(),(self.height()-36)/self.pm.height())
        self.off=(np.array([self.width(),self.height()])-self.zoom*np.array([self.pm.width(),self.pm.height()]))/2
        self.update()
    def resizeEvent(self,ev): self.fit()
    def pos(self,p): return self.off+np.asarray(p)*self.zoom*self.unit
    def world(self,p): return (p-self.off)/(self.zoom*self.unit)
    def magnify(self,f,at=None):
        if self.pm is None:return
        if at is None:at=np.array([self.width()/2,self.height()/2])
        new=np.clip(self.zoom*f,.015,24)
        self.off=at-(at-self.off)*new/self.zoom
        self.zoom=new; self.update()
    def wheelEvent(self,ev): self.magnify(1.22**(ev.angleDelta().y()/120),arr(ev.position()))
    def paintEvent(self,ev):
        p=QPainter(self)
        grad=QLinearGradient(0,0,0,self.height())
        grad.setColorAt(0,QColor('#454545'));grad.setColorAt(1,QColor('#2b2b2b'))
        p.fillRect(self.rect(),grad)
        if not self.pm:
            p.setPen(QColor('#bdbdbd'))
            font=p.font();font.setPixelSize(15);p.setFont(font)
            p.drawText(self.rect(),Qt.AlignCenter,'Open photos to start\nSelect one or more photos, or drop a session here.')
            return
        p.setRenderHint(QPainter.SmoothPixmapTransform)
        p.setRenderHint(QPainter.Antialiasing)
        a=self.a
        p.save(); p.translate(q(self.off)); p.scale(self.zoom,self.zoom)
        if a.raw or a.photo.isChecked(): p.drawPixmap(0,0,self.pm)
        else:p.fillRect(self.pm.rect(),QColor('#262626'))
        p.restore()
        def path(points,color,closed=True,dots=False):
            if len(points)==0:return
            pts=[q(x) for x in self.pos(points)]
            p.setPen(QPen(QColor(color),2))
            if closed and len(points)>2:
                fill=QColor(color); fill.setAlpha(27); p.setBrush(fill)
                p.drawPolygon(QPolygonF(pts))
            else:p.drawPolyline(QPolygonF(pts))
            p.setBrush(Qt.NoBrush)
            if dots:
                p.setPen(QPen(QColor('#16191e'),1.2));p.setBrush(QColor(color))
                for pt in pts:p.drawEllipse(pt,4.4,4.4)
                p.setBrush(Qt.NoBrush)
        def tag(pt,t,color):
            width=p.fontMetrics().horizontalAdvance(t)+16
            x=max(3,min(pt[0]-width/2,self.width()-width-4)); y=max(3,min(pt[1]-13,self.height()-29))
            p.setPen(Qt.NoPen);p.setBrush(QColor('#e5232323'))
            p.drawRoundedRect(QRectF(x,y,width,25),5,5);p.setPen(QColor(color))
            p.drawText(QRectF(x,y,width,25),Qt.AlignCenter,t);p.setBrush(Qt.NoBrush)
        if a.raw:
            for start in range(0,len(a.picks),4):
                pts=a.picks[start:start+4]
                col=TEAL if a.mode.currentIndex()==4 else ACC
                path(pts,col,len(pts)==4,True)
                if a.mode.currentIndex()==4 and len(pts)==4:
                    tag(self.pos(np.mean(pts,axis=0)),f'Card {1+start//4}',col)
                    p.setBrush(Qt.NoBrush)
                else:
                    for i,pt in enumerate(pts):tag(self.pos(pt)+[0,-19],str(i+1),col)
        else:
            for i,s in enumerate(a.shapes):
                sel=i==a.sel; col=ACC if sel else TEAL
                path(s['points'],col,True,sel and a.tool=='Edit')
                if a.names.isChecked():
                    tag(self.pos(np.mean(s['points'],axis=0)),s['name'],col)
            a.draw_marks(p)
            if self.draft:path(self.draft+[self.world(self.mouse).tolist()],ACC,False,True)
            if self.measure:
                pts=self.measure if len(self.measure)==2 else self.measure+[self.world(self.mouse).tolist()]
                path(pts,'#ffdf78',False,True)
                tag(self.pos(np.mean(pts,axis=0))+[0,-18],f'{math.dist(*pts):.2f} mm','#ffdf78')
            if a.sample is not None and a.method.currentIndex()==0:
                p.setPen(QPen(QColor('#f7ce61'),2)); p.drawEllipse(q(self.pos(a.sample)),7,7)
        p.end()
    def mousePressEvent(self,ev):
        if self.pm is None:
            if ev.button()==L:self.a.open_file()
            return
        self.setFocus(); a=self.a; m=arr(ev.position()); u=self.world(m).tolist()
        if ev.button()==M or (ev.button()==L and ev.modifiers()&Qt.AltModifier):
            self.pan=m;return
        if a.raw:
            if a.mode.currentIndex()==0: return
            if ev.button()==R:
                if a.picks:
                    if a.mode.currentIndex()==4:
                        for start in range(0,len(a.picks)-3,4):
                            if cv.pointPolygonTest(np.float32(a.picks[start:start+4]),tuple(u),False)>=0:
                                del a.picks[start:start+4]
                                break
                        else:a.picks.pop()
                    else:a.picks.pop()
            elif ev.button()==L and self.pm.rect().contains(q(u).toPoint()):
                for j,pt in enumerate(a.picks):
                    if np.linalg.norm(self.pos(pt)-m)<10:self.drag=j;return
                if a.mode.currentIndex()!=4 and len(a.picks)==a.need():a.picks=[]
                a.picks.append(u)
            a.pick_hint();a.mark_dirty(); self.update(); return
        if a.mark_mode():
            self.mouse=m;a.mark_press(ev,m,u);self.update();return
        if a.tool=='Trace':
            if ev.button()==R:
                if self.draft:self.draft.pop()
            elif self.pm.rect().contains(q(np.array(u)*self.unit).toPoint()):
                if len(self.draft)>=3 and np.linalg.norm(self.pos(self.draft[0])-m)<9:a.finish()
                else:self.draft.append(u)
        elif a.tool=='Measure':
            if ev.button()==R:self.measure=[]
            else:
                if len(self.measure)==2:self.measure=[]
                self.measure.append(u)
                if len(self.measure)==2:a.say(f'Measured {math.dist(*self.measure):.2f} mm   •   Click again to start another measurement.')
        elif a.tool=='Sample':
            if self.pm.rect().contains(q(np.array(u)*self.unit).toPoint()):
                a.mark_dirty();a.sample=u;a.method.setCurrentIndex(0);a.choose('Edit');a.say('Background sampled. Click Detect outlines to apply.')
        elif a.tool=='Edit':
            if a.sel>=0:
                pts=a.shapes[a.sel]['points']; screen=self.pos(pts)
                dist=np.linalg.norm(screen-m,axis=1); i=int(dist.argmin())
                if dist[i]<9:
                    if ev.button()==R:
                        if len(pts)>3:a.record();pts.pop(i);a.changed()
                    else:a.record();self.drag=i
                    return
                seg=np.roll(screen,-1,axis=0)-screen
                t=np.clip(np.sum((m-screen)*seg,axis=1)/np.maximum((seg**2).sum(axis=1),1.e-10),0,1)
                distances=np.linalg.norm(screen+seg*t[:,None]-m,axis=1); j=int(distances.argmin())
                if distances[j]<7 and ev.button()==L:
                    a.record();pts.insert(j+1,u);self.drag=j+1;a.changed();return
            if ev.button()==L:
                for i in reversed(range(len(a.shapes))):
                    if cv.pointPolygonTest(np.float32(a.shapes[i]['points']),tuple(u),True)>=-5/(self.zoom*self.unit):
                        a.pick(i);break
                else:a.pick(-1)
        self.update()
    def mouseMoveEvent(self,ev):
        m=arr(ev.position());self.mouse=m
        if self.pan is not None:self.off+=m-self.pan;self.pan=m
        elif self.drag is not None and self.a.raw:
            if self.drag<len(self.a.picks):self.a.picks[self.drag]=self.world(m).tolist();self.a.mark_dirty()
        elif self.drag is not None and self.a.sel>=0:
            self.a.shapes[self.a.sel]['points'][self.drag]=self.world(m).tolist()
            self.a.dirty=True;self.a.stats()
        self.update()
    def mouseReleaseEvent(self,ev):
        if self.a.mark_mode() and ev.button()==L:self.a.mark_release(ev)
        self.pan=None;self.drag=None

class Window(QWidget,MarkEditor):
    def __init__(self,initial=None,ferret=None,parent=None):
        super().__init__()
        self.link=link.Link(ferret,link.Program(parent) if parent else None) if ferret else None
        self._dirty=False;self.rev=0;self.closing=False;self.asking=False;self.sending=False
        self.name_window()
        self.resize(1230,815);self.setMinimumSize(860,570);self.setAcceptDrops(True)
        self.setWindowIcon(QIcon(str(Path(__file__).with_name('icon.ico'))))
        self.sel=-1;self.shapes=[];self.raw=True;self.dirty=False;self.cal=None;self.picks=[];self.sample=None
        self.undo=[];self.redo=[];self.tool='Edit';self.src=None;self.found={}
        root=QVBoxLayout(self);root.setContentsMargins(14,12,14,10);root.setSpacing(10)
        self.photos=[];self.active=-1;self.restoring=False
        self.selector=QComboBox();self.selector.setPlaceholderText('No photos')
        self.selector.setToolTip('Switch photos   •   Ctrl + Page Up / Page Down')
        self.selector.setSizePolicy(QSizePolicy.Ignored,QSizePolicy.Fixed)
        self.selector.setMinimumWidth(175);self.selector.setMinimumContentsLength(12)
        self.dropbtn=button('×',self.remove_photo);self.dropbtn.setFixedWidth(28)
        self.dropbtn.setToolTip('Remove this photo from the session')
        self.savebtn=button('Save session',self.save)
        self.exportbtn=button('Export…',self.export)
        self.sendbtn=button('Send to Ferret Pattern',self.send,'primary')
        self.sendbtn.setToolTip('Put these pieces, with their arrows and marks, on the fabric in Ferret Pattern. Send again after a change: the pieces are updated there and your work on them is kept.')
        self.openbtn=button('Open…',self.open_file)
        self.openbtn.setToolTip('Add one or more photos, or open a saved session')
        top=row(label('Ferret Capture','title'),self.selector,self.dropbtn,self.openbtn,self.savebtn,self.exportbtn,self.sendbtn)
        top.setStretch(1,1);root.addLayout(top)
        self.selector.currentIndexChanged.connect(self.switch_photo)
        layout=QHBoxLayout();root.addLayout(layout,1)
        left=QVBoxLayout();layout.addLayout(left,1)
        self.view=View(self)
        self.tools={x:button(x,lambda t=x:self.choose(t)) for x in ['Edit','Trace','Measure']}
        for b in self.tools.values():b.setCheckable(True)
        self.photo=QCheckBox('Photo');self.names=QCheckBox('Names')
        for b in [self.photo,self.names]:
            b.setChecked(b is self.photo);b.toggled.connect(self.view.update)
        left.addLayout(row(*self.tools.values(),None,self.photo,self.names,None,button('−',lambda:self.view.magnify(.8)),
                           button('+',lambda:self.view.magnify(1.25)),button('Fit',self.view.fit)))
        left.addWidget(self.view,1)
        self.hint=label('','hint'); self.hint.setSizePolicy(QSizePolicy.Expanding,QSizePolicy.Preferred)
        self.done=button('Close trace',self.finish,'primary')
        left.addLayout(row(self.hint,self.done,button('Undo',self.back),button('Redo',lambda:self.back(True))))
        self.tabs=QTabWidget();self.tabs.setFixedWidth(310);layout.addWidget(self.tabs)
        def page(title):
            sc=QScrollArea();sc.setWidgetResizable(True);sc.setFrameShape(QFrame.NoFrame)
            sc.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
            wid=QWidget();sc.setWidget(wid)
            v=QVBoxLayout(wid);v.setSpacing(9);v.setContentsMargins(12,14,12,12)
            self.tabs.addTab(sc,title)
            return v
        v=page('1   Calibrate')
        self.mode=QComboBox();self.mode.addItems(e.MODES)
        v.addWidget(button('Auto-detect references',self.find));v.addWidget(label('REFERENCE','cap'));v.addWidget(self.mode)
        self.guide=label('','hint');v.addWidget(self.guide)
        self.w=spin(800,1,20000,' mm',2);self.h=spin(600,1,20000,' mm',2)
        self.form=QFormLayout();self.wlab=label('Width')
        self.form.addRow(self.wlab,self.w);self.form.addRow('Height',self.h);v.addLayout(self.form)
        v.addWidget(label('Use actual measurements. For a printed sheet check both dimensions with a ruler.','sub'))
        self.ref=label('','hint');v.addWidget(self.ref)
        v.addWidget(button('Clear points',self.clear))
        v.addWidget(button('Calibrate + detect',self.apply,'primary'))
        v.addWidget(label('A second measurement','cap'))
        v.addWidget(label('After calibration use Measure on a ruler or check bar in the photo. Curled tape, wide lenses and tilted reference sheets can distort results.','sub'))
        v.addStretch()
        v=page('2   Outlines')
        self.summary=label('','hint');v.addWidget(self.summary);self.size=label('','cap');v.addWidget(self.size)
        self.method=QComboBox();self.method.addItems(e.METHODS);v.addWidget(self.method)
        self.threshold=spin(42,1,254,'',0); self.area=spin(4,.1,5000,' cm²');self.eps=spin(1,.1,20,' mm')
        form=QFormLayout();form.addRow('Threshold',self.threshold);form.addRow('Min. area',self.area);form.addRow('Simplify',self.eps)
        v.addLayout(form)
        v.addLayout(row(button('Pick background',lambda:self.choose('Sample')),button('Reset',self.reset_detection)))
        v.addWidget(button('Detect outlines',self.run,'primary'))
        self.count=label('OUTLINES','cap');v.addWidget(self.count)
        self.list=QListWidget();self.list.setMinimumHeight(108);v.addWidget(self.list,1)
        self.name=QLineEdit();self.name.setPlaceholderText('Select an outline')
        v.addLayout(row(self.name,button('Remove',self.remove)))
        self.info=label('','hint');self.info.setMinimumHeight(46);v.addWidget(self.info)
        self.setup_marks(page('3   Marks'),label,row,button)
        self.status=label('','status');root.addWidget(self.status)
        self.tabs.currentChanged.connect(self.switch);self.mode.currentIndexChanged.connect(self.mode_change)
        self.list.currentRowChanged.connect(self.pick);self.name.editingFinished.connect(self.rename)
        self.method.currentIndexChanged.connect(lambda i:self.threshold.setValue(42 if i==0 else 68 if i==3 else 128))
        for key,fn in [('Ctrl+O',self.open_file),('Ctrl+S',self.save),('Ctrl+E',self.export),
                       ('Ctrl+Z',self.back),('Ctrl+Y',lambda:self.back(True)),('Delete',self.remove),
                       ('Escape',self.cancel),('Return',self.enter),('F',self.view.fit)]:
            sh=QShortcut(QKeySequence(key),self);sh.activated.connect(fn)
        self.tabs.setEnabled(False)
        self.tabs.setTabEnabled(1,False);self.tabs.setTabEnabled(2,False)
        self.mode_change()
        self.choose('Edit')
        self.show_counts()
        for ctrl in (self.w,self.h,self.threshold,self.area,self.eps):ctrl.valueChanged.connect(self.mark_dirty)
        for ctrl in (self.mode,self.method):ctrl.currentIndexChanged.connect(self.mark_dirty)
        self.nextPhoto=QShortcut(QKeySequence('Ctrl+PgDown'),self)
        self.nextPhoto.activated.connect(lambda:self.switch_photo((self.active+1)%len(self.photos)) if self.photos else None)
        self.prevPhoto=QShortcut(QKeySequence('Ctrl+PgUp'),self)
        self.prevPhoto.activated.connect(lambda:self.switch_photo((self.active-1)%len(self.photos)) if self.photos else None)
        self.hint.setText('Ctrl O  Open photo or session')
        self.say('Open one or more photos or drop them here to start.')
        QTimer.singleShot(0,lambda:self.start(initial))
        self.watch=QTimer(self);self.watch.timeout.connect(self.listen);self.watch.start(300)
    def name_window(self):
        self.setWindowTitle('Ferret Capture   v0.9'+('   /   connected to Ferret Pattern' if self.link else ''))
    @property
    def dirty(self):
        """There is photo work that is neither saved as a session nor in Ferret Pattern."""
        return self._dirty
    @dirty.setter
    def dirty(self,on):
        self._dirty=on
        if on:self.rev+=1
    def to_front(self):
        self.setWindowState(self.windowState()&~Qt.WindowMinimized);self.show();self.raise_();self.activateWindow()
    def listen(self):
        """What Ferret Pattern asks for: come to the front, or close along with it."""
        if not self.link:return
        if self.link.wants_front():self.to_front()
        # one question at a time: an open window of this app is answered first
        if self.asking or self.closing or QApplication.activeModalWidget():return
        if not self.sending:self.open_given()
        if self.link.wants_quit():
            # close() is False when the person cancels: Ferret Pattern stays open too. Pieces on
            # their way close this window when they arrive
            if not self.close() and not self.sending:self.link.stay()
        elif self.link and self.link.gone():
            alone=self.link.made
            self.go_alone()
            # Ferret Pattern opened this window, so the two go together
            if not alone:self.close()
    def open_given(self):
        """Open the photos that Ferret Pattern wants to have changed here."""
        got=self.link.to_open() if self.link else None
        if not got:return
        given,pick=got
        if given:
            if not self.discard('opening the photos from Ferret Pattern',self.open_given):
                if not self.sending:self.link.opened(False)
                return
            try:items=[self.link.photo(g) for g in given]
            except Exception as ex:
                self.link.opened(False);self.warn('The photos from Ferret Pattern could not be opened. '+str(ex));return
            self.view.draft=[];self.photos=items;self.active=-1
            self.link.had={item.data['uid'] for item in items}
        self.link.opened()
        at=[(i,j) for i,item in enumerate(self.photos) for j,s in enumerate(self.shapes if i==self.active else item.data['pieces']) if pick and s.get('id')==pick]
        i,j=at[0] if at else (0,None)
        if (given or at) and i!=self.active:
            if given or self.may_switch():
                if not given:self.remember()
                self.activate(i)
        if at and i==self.active and not self.raw:self.pick(j)
        if given:
            self.dirty=False
            self.say(f'{len(given)} photo'+('s' if len(given)!=1 else '')+' from the project in Ferret Pattern. Change what you like and send again: your work there is kept.')
    def go_alone(self):
        """Ferret Pattern is gone: there is nobody to send to any more."""
        if self.sending:self.sending=False;self.dirty=True
        self.link.tidy();self.link=None;self.name_window();self.show_counts()
        self.say('Ferret Pattern has closed. Your photos are still here: save a session, or send them to open it again.')
    def start(self,path):
        if path:self.load_many(path if isinstance(path,list) else [path])

    def say(self,t):self.status.setText(t)
    def warn(self,t):QMessageBox.warning(self,'Ferret Capture',str(t))
    def confirm(self,t):
        return QMessageBox.question(self,'Ferret Capture',t,QMessageBox.Yes|QMessageBox.No,QMessageBox.No)==QMessageBox.Yes
    def unsaved(self):
        """What would be lost now, in words; empty when nothing would."""
        n=sum(len(self.shapes) if i==self.active else len(p.data['pieces']) for i,p in enumerate(self.photos))
        work=n or self.picks or self.cal or any(p.data['cal'] or p.data['pieces'] for p in self.photos)
        out=[]
        if self.dirty and work:
            k=len(self.photos);photos='1 photo' if k==1 else f'{k} photos'
            what=(f'{n} outline'+('s' if n!=1 else '')+f' from {photos}') if n else f'The calibration of {photos}'
            many=n!=1 if n else False
            if self.link:out.append(f'{what} {"are" if many else "is"} not in Ferret Pattern yet, and not saved as a session.')
            else:out.append(f'{what} {"are" if many else "is"} not saved.')
        if self.view.draft:out.append('The outline you are tracing is not finished and will be lost.')
        return ' '.join(out)
    def ask_keep(self,before,text):
        """'send', 'save', 'drop' or 'cancel'."""
        box=QMessageBox(self);box.setWindowTitle('Ferret Capture');box.setIcon(QMessageBox.Question)
        box.setText(f'<b>Keep your photo work before {before}?</b>');box.setInformativeText(text)
        got={}
        can=self.dirty and not self.view.draft
        if can and (self.shapes or any(p.data['pieces'] for p in self.photos)):
            got[box.addButton('Send to Ferret Pattern',QMessageBox.AcceptRole)]='send'
        if can:got[box.addButton('Save session…',QMessageBox.AcceptRole)]='save'
        got[box.addButton("Don't save",QMessageBox.DestructiveRole)]='drop'
        no=box.addButton('Cancel',QMessageBox.RejectRole);got[no]='cancel'
        box.setDefaultButton(next(iter(got)));box.setEscapeButton(no)
        box.exec()
        return got.get(box.clickedButton(),'cancel')
    def discard(self,before='opening another session',then=None):
        """True when the work on screen may go: nothing to lose, saved just now, or not wanted.
        `then` runs later, once pieces that were sent have arrived."""
        text=self.unsaved()
        if not text:return True
        self.asking=True
        try:
            does=self.ask_keep(before,text)
            if does=='drop':return True
            if does=='save':
                self.save();return not self.dirty
            if does=='send':
                self.send(then)
            return False
        finally:self.asking=False
    def closeEvent(self,ev):
        if self.closing:self.watch.stop();return
        def sent():
            if self.link and self.link.made:self.link.tidy()
            self.closing=True;self.close()
        self.sending=False
        # when the pieces are on their way this window closes as soon as they have arrived
        if self.asking or not self.discard('closing',sent):ev.ignore();return
        # the folder this window made goes with it, unless Ferret Pattern still has to read it
        if self.link and self.link.made:self.link.tidy()
        self.watch.stop()
    def dragEnterEvent(self,ev):
        if ev.mimeData().hasUrls():ev.acceptProposedAction()
    def dropEvent(self,ev):
        self.load_many([url.toLocalFile() for url in ev.mimeData().urls() if url.isLocalFile()])
    def open_file(self):
        paths=QFileDialog.getOpenFileNames(self,'Add photos or open a session','',
            'Photos and sessions (*.jpg *.jpeg *.png *.webp *.tif *.tiff *.bmp *.fscan);;All files (*)')[0]
        self.load_many(paths)
    def load(self,path):
        self.load_many([str(path)])
    def may_switch(self):
        if self.view.draft:
            self.say('Finish or cancel the trace before changing photos.')
            return False
        if self.mark_mode():self.finish_code()
        elif not self.raw:self.rename()
        return True
    def controls(self):
        return dict(mode=self.mode.currentIndex(),width=self.w.value(),height=self.h.value(),points=copy.deepcopy(self.picks))
    def remember(self):
        if self.active<0:return
        item=self.photos[self.active]
        item.data.update(cal=self.cal,raw=self.raw,pieces=self.shapes,found=self.found,
                         draft=self.controls(),settings=self.settings(),sample=self.sample,sel=self.sel)
        item.undo=self.undo;item.redo=self.redo
        item.view=(self.view.zoom,self.view.off.copy(),self.view.width(),self.view.height())
    def show_counts(self):
        self.selector.blockSignals(True);self.selector.clear()
        count=0;need=0
        for i,item in enumerate(self.photos):
            n=len(self.shapes) if i==self.active else len(item.data['pieces'])
            pending=(not self.cal if i==self.active else batch.modified_cal(item.data))
            count+=n
            state='Calibrate' if pending else f'{n} outline'+('s' if n!=1 else '')
            if pending or not n:need+=1
            self.selector.addItem(f'{i+1}/{len(self.photos)}   {item.name}   ·   {state}')
            self.selector.setItemData(i,item.name,Qt.ToolTipRole)
        self.selector.setCurrentIndex(self.active);self.selector.blockSignals(False)
        self.selector.setEnabled(bool(self.photos))
        self.dropbtn.setEnabled(bool(self.photos))
        self.savebtn.setEnabled(bool(self.photos))
        self.exportbtn.setEnabled(bool(self.photos));self.sendbtn.setEnabled(bool(self.photos or (self.link and self.link.had)))
        self.exportbtn.setText(f'Export all ({count})…' if len(self.photos)>1 else 'Export…')
        self.exportbtn.setToolTip(f'{need} photos need review' if need else 'Export all outlines at measured size')
    def switch_photo(self,i):
        if self.active==i or i<0:return
        if not self.may_switch():self.show_counts();return
        self.remember()
        self.activate(i)
    def activate(self,i):
        item=self.photos[i]; d=item.data
        img=item.image()
        result=e.rectify(img,d['cal']) if d['cal'] else (None,None,None)
        self.restoring=True
        try:
            self.active=i;self.view.draft=[];self.view.drag=None
            self.src=img;self.found=d.get('found',{});self.cal=d['cal']
            self.shapes=d['pieces'];self.sample=d.get('sample')
            self.undo=item.undo;self.redo=item.redo
            self.warp,self.ppm,self.valid=result
            self.raw=bool(d.get('raw') or not self.cal)
            self.tabs.blockSignals(True);self.tabs.setEnabled(True)
            self.tabs.setTabEnabled(1,self.cal is not None);self.tabs.setTabEnabled(2,self.cal is not None)
            self.tabs.setCurrentIndex(0 if self.raw else 1);self.tabs.blockSignals(False)
            draft=d['draft']
            self.mode.setCurrentIndex(draft['mode']);self.mode_change()
            self.w.setValue(draft['width']);self.h.setValue(draft['height'])
            self.picks=copy.deepcopy(draft['points']);self.pick_hint()
            params=d['settings'];self.method.setCurrentIndex(params[0])
            for o,num in zip((self.threshold,self.area,self.eps),params[1:]):o.setValue(num)
            if not self.raw:batch.look_for_marks(self.warp,self.ppm,self.shapes)
            if self.raw:
                self.view.show_image(self.src,1);self.choose('Edit');self.refresh(d.get('sel',-1))
            else:
                self.editor();self.pick(d.get('sel',0 if self.shapes else -1))
            if item.view and item.view[2:]==(self.view.width(),self.view.height()):
                self.view.zoom,self.view.off=item.view[0],item.view[1].copy()
            self.show_counts()
            if self.raw:
                self.say((item.note+'   ' if item.note else '')+'Check the reference and apply calibration for this photo.')
            elif not self.shapes:self.say('No outlines here. Adjust detection or trace a piece by hand.')
            else:self.say(f'Photo {i+1} of {len(self.photos)}   •   {self.summary.text()}   •   {len(self.shapes)} outlines. Verify scale with Measure.')
        finally:self.restoring=False
    def remove_photo(self):
        if self.active<0 or not self.may_switch():return
        i=self.active
        if not self.confirm(f'Remove {self.photos[i].name} and its edits from this session? The original file will stay on disk.'):return
        self.photos.pop(i);self.active=-1
        if self.photos:
            self.dirty=True;self.activate(min(i,len(self.photos)-1))
        else:
            self.src=self.cal=self.warp=self.valid=None;self.raw=True
            self.shapes=[];self.undo=[];self.redo=[];self.picks=[];self.found={};self.sample=None
            self.tabs.blockSignals(True);self.tabs.setCurrentIndex(0);self.tabs.setTabEnabled(1,False);self.tabs.setTabEnabled(2,False)
            self.tabs.blockSignals(False);self.tabs.setEnabled(False)
            self.view.pm=None;self.view.draft=[];self.view.measure=[];self.mode.setCurrentIndex(0);self.mode_change()
            self.refresh(-1);self.choose('Edit');self.show_counts()
            self.say('Open photos or drop them here to start.');self.dirty=False
    def mark_dirty(self,*args):
        if not self.restoring and self.active>=0:self.dirty=True
    def load_many(self,paths):
        if not paths or not self.may_switch():return
        if any(str(p).lower().endswith('.fscan') for p in paths):
            if len(paths)!=1:
                self.warn('Open one session at a time, then add photos to it.');return
            if not self.discard():return
            try:
                items,i=batch.load_project(paths[0])
            except Exception as ex:self.warn(ex);return
            self.photos=items;self.activate(i);self.dirty=False
            return
        self.remember()
        start=len(self.photos);errors=[]
        sources={item.source for item in self.photos}
        progress=QProgressDialog('Reading photos…','Stop',0,len(paths),self)
        progress.setWindowTitle('Ferret Capture');progress.setWindowModality(Qt.WindowModal)
        progress.setMinimumDuration(350 if len(paths)>1 else 5000)
        QApplication.setOverrideCursor(Qt.WaitCursor)
        try:
            for j,path in enumerate(paths):
                progress.setLabelText(f'Calibrating {j+1} of {len(paths)}   •   {Path(path).name}')
                progress.setValue(j);QApplication.processEvents()
                if progress.wasCanceled():break
                try:
                    key=os.path.normcase(os.path.abspath(path))
                    if key in sources:
                        errors.append(Path(path).name+' is already loaded.');continue
                    img,raw=e.load_photo(path)
                    if any(p.png==raw for p in self.photos):
                        errors.append(Path(path).name+' is already loaded.');continue
                    item=batch.import_image(img,Path(path).name,key,raw)
                    self.photos.append(item);sources.add(key)
                except Exception as ex:errors.append(Path(path).name+' — '+str(ex))
        finally:
            progress.close();progress.deleteLater();QApplication.restoreOverrideCursor()
        if len(self.photos)>start:
            self.activate(start);self.dirty=True
            pending=[str(i+1) for i,t in enumerate(self.photos) if not t.data['cal']]
            if pending and len(self.photos)>1:self.say('Calibration needed for photo '+', '.join(pending)+'. Select each one above.')
        if errors:self.warn('\n'.join(errors))
    def new(self,img,title):
        self.remember()
        self.photos.append(batch.import_image(img,title))
        self.activate(len(self.photos)-1);self.dirty=True

    def need(self):return [4,4,4,2,8][self.mode.currentIndex()]
    def find(self):
        self.mark_dirty()
        QApplication.setOverrideCursor(Qt.WaitCursor)
        try:
            self.found,cal,note=e.auto_reference(self.src)
            if cal:
                self.mode.setCurrentIndex(cal['mode']);self.mode_change()
                self.picks=cal['points'];self.pick_hint();self.view.update()
                if not self.cal:
                    self.apply(automatic=True)
                    if self.cal:
                        self.say(f'Auto   •   {note}   /   {len(self.shapes)} outlines. Review references under Calibrate and verify scale with Measure.')
                else:
                    self.say(f'Found {note}. Apply to replace the current outlines, or return to Outlines to keep them.')
            else:
                self.mode.setCurrentIndex(0 if len(self.found)==4 else 4)
                self.mode_change()
                self.say(note+'   Choose a reference or adjust points manually.')
        except Exception as ex:
            self.say('Automatic calibration failed. Choose a manual reference. '+str(ex))
        finally:QApplication.restoreOverrideCursor()
    def clear(self):
        if self.mode.currentIndex()==0:self.mode.setCurrentIndex(1)
        self.picks=[];self.pick_hint();self.mark_dirty();self.view.update()
    def mode_change(self,*args):
        i=self.mode.currentIndex()
        self.picks=[self.found[k] for k in (0,1,3,2)] if i==0 and len(self.found)==4 else []
        if i==0:self.w.setValue(800);self.h.setValue(600)
        if i==2:self.w.setValue(210);self.h.setValue(297)
        if i==3:self.w.setValue(100)
        if i==4:
            self.w.setValue(85.6);self.h.setValue(53.98)
            if not self.cal:self.threshold.setValue(46);self.area.setValue(8);self.eps.setValue(1.8)
        self.form.setRowVisible(1,i!=3);self.wlab.setText('Distance' if i==3 else 'Width')
        self.guide.setText(['Use all four Ferret tiles. Enter the measured centre spacing. Keep pieces clear of the tiles.',
            'Click the corners of a known rectangle enclosing the pieces. Only its interior is scanned.',
            'Click a known flat rectangle beside the pieces. Defaults to portrait A4. The whole photo is corrected. Check scale at the far edge.',
            'Click two ends of a known span. This sets scale only. Use a straight overhead photo with no perspective tilt.',
            'Use 2 or more equal cards. Drag corners to adjust. Right-click inside a card to remove it. To add one, click 4 corners clockwise, starting along a long edge.'][i])
        self.pick_hint();self.view.update()
    def pick_hint(self):
        i=self.mode.currentIndex(); n=len(self.picks)
        if i==0:self.ref.setText(f'{len(self.found)} / 4 markers found. '+('Ready.' if n==4 else 'Try Frame or another reference.'))
        elif i==4 and n>=8 and not n%4:self.ref.setText(f'{n//4} cards ready. Add more or apply.')
        elif n==self.need():self.ref.setText('Ready. Right-click to undo a point.')
        elif i==4:
            self.ref.setText(f'Card {1+n//4}   /   point {1+n%4} of 4   •   '+['Start of long edge','End of long edge','Next corner clockwise','Last corner'][n%4])
        else:
            order=['first end','other end'] if i==3 else ['top left','top right','bottom right','bottom left']
            self.ref.setText(f'{n} / {len(order)}   •   Click {order[n]}.')
    def switch(self,i):
        if self.src is None:return
        if i!=1 and self.view.draft:
            self.tabs.blockSignals(True);self.tabs.setCurrentIndex(1);self.tabs.blockSignals(False)
            self.say('Close or cancel the trace before switching tabs.');return
        if i==2 and self.cal:
            if self.raw:
                self.editor()
                self.tabs.blockSignals(True);self.tabs.setCurrentIndex(2);self.tabs.blockSignals(False)
            self.enter_marks();return
        if i==0:
            self.raw=True
            if self.cal:self.restore_cal()
            self.view.show_image(self.src,1);self.choose('Edit')
            self.say('Applying calibration replaces current outlines. Switch to Outlines to return without applying.')
        elif self.cal:
            if self.raw:self.editor()
            else:self.choose('Edit')
            self.say('Use Measure to check scale. Open Marks to review arrows and ticks.')
    def restore_cal(self):
        self.mode.setCurrentIndex(self.cal['mode']);self.w.setValue(self.cal['width']);self.h.setValue(self.cal['height'])
        self.picks=copy.deepcopy(self.cal['points']);self.pick_hint()
    def apply(self,automatic=False):
        if self.cal and not self.confirm('Recalibrate this photo and find its outlines again? Pieces that are found again keep their names and checked marks. Its undo history is cleared, and other photos stay unchanged.'):return
        cal=dict(mode=self.mode.currentIndex(),points=copy.deepcopy(self.picks),width=self.w.value(),height=self.h.value())
        try:
            warp,ppm,valid=e.rectify(self.src,cal)
            shapes,clipped=e.detect(warp,ppm,valid,*self.settings())
        except Exception as ex:
            if automatic:self.say('Check the references and adjust manually. '+str(ex))
            else:self.warn(ex)
            return
        if self.cal:
            # the same place on the photo, in the old and in the new millimetres
            H=e.plane(self.src.shape,cal)[0]@np.linalg.inv(e.plane(self.src.shape,self.cal)[0])
            batch.keep_known(self.shapes,shapes,H)
        batch.look_for_marks(warp,ppm,shapes)
        if automatic:cal['automatic']=True
        self.cal=cal;self.warp=warp;self.ppm=ppm;self.valid=valid;self.sample=None
        self.undo.clear();self.redo.clear();self.dirty=True
        self.shapes=shapes;self.editor();self.report(clipped)
    def editor(self):
        self.raw=False
        self.tabs.blockSignals(True);self.tabs.setTabEnabled(1,True);self.tabs.setTabEnabled(2,True);self.tabs.setCurrentIndex(1);self.tabs.blockSignals(False)
        self.view.show_image(self.warp,self.ppm);self.choose('Edit')
        ref=e.MODES[self.cal['mode']]
        if self.cal['mode']==4:ref=f"{len(self.cal['points'])//4} cards"
        self.summary.setText(('Auto   /   ' if self.cal.get('automatic') else 'Reference   /   ')+ref)
        h,w=self.warp.shape[:2];self.size.setText(f'{w/self.ppm:.1f} × {h/self.ppm:.1f} mm   /   FIELD')
        self.refresh(0)
    def settings(self):return [self.method.currentIndex(),self.threshold.value(),self.area.value(),self.eps.value()]
    def reset_detection(self):
        self.mark_dirty();self.sample=None;self.method.setCurrentIndex(0);self.threshold.setValue(42);self.area.setValue(4);self.eps.setValue(1);self.view.update()
    def run(self):
        if self.raw:return
        if self.view.draft:self.warn('Close or cancel your trace first.');return
        if any(m['accepted'] for _,m in self.iter_marks()) and not self.confirm('Find the outlines on this photo again? Pieces that are found again keep their names and checked marks. Undo restores the rest.'):return
        try:shapes,clipped=e.detect(self.warp,self.ppm,self.valid,*self.settings(),self.sample)
        except Exception as ex:self.warn(ex);return
        self.record();batch.keep_known(self.shapes,shapes);batch.look_for_marks(self.warp,self.ppm,shapes)
        self.shapes=shapes;self.choose('Edit');self.changed(0);self.report(clipped)
    def report(self,count):
        self.say(f'{len(self.shapes)} outlines   •   {count} touching the frame or mask skipped. '+('Check scale with Measure. Remove the check bar if detected.' if self.shapes else 'Try a background sample, adjust threshold or trace manually.'))


    def choose(self,t):
        if self.view.draft and not self.confirm('Discard the current unfinished trace?'):
            for k,b in self.tools.items():b.setChecked(k==self.tool)
            return
        if t!='Marks' and self.mark_mode():
            self.tabs.blockSignals(True);self.tabs.setCurrentIndex(1);self.tabs.blockSignals(False)
        self.gesture=None;self.mark_id=None;self.draw_kind=None
        self.tool=t; self.view.drag=None;self.view.draft=[];self.view.measure=[]
        for k,b in self.tools.items():
            b.setEnabled(not self.raw);b.setChecked(t==k and not self.raw)
        self.done.setVisible(t=='Trace')
        for widget in (self.photo,self.names):
            widget.setEnabled(not self.raw)
        self.hint.setText('Wheel to zoom   •   Middle drag or Alt + drag to pan' if self.raw else {
            'Edit':'Drag a point  ·  Click edge to add  ·  Right-click point to remove  ·  Wheel zoom  ·  Middle drag pans',
            'Marks':'Select a mark or draw one on the photo.',
            'Trace':'Click points  ·  Right-click undoes last point  ·  Enter closes  ·  Esc cancels',
            'Sample':'Click an empty part of the mat. Then detect again.',
            'Measure':'Click two points to measure. Right-click to reset. Esc returns to editing.'}[t])
        self.view.setCursor(Qt.PointingHandCursor if self.src is None else Qt.ArrowCursor if t=='Edit' and not self.raw else Qt.CrossCursor)
        self.view.update()
    def cancel(self):
        if self.mark_mode():self.start_draw(None);self.view.update();return
        self.view.draft=[]
        if self.raw and self.src is not None:self.clear()
        else:self.choose('Edit')
    def enter(self):
        if self.mark_mode():
            if self.code.hasFocus():self.code.clearFocus()
            elif self.current_mark() and not self.current_mark()['accepted']:self.mark_action('keep')
            return
        if self.tool=='Trace':self.finish()
        elif self.name.hasFocus():self.name.clearFocus()
    def finish(self):
        if not e.simple(self.view.draft):self.say('Trace at least 3 points without crossing the outline.');return
        self.record();self.shapes.append(dict(name=f'Trace {len(self.shapes)+1:02d}',points=self.view.draft))
        batch.look_for_marks(self.warp,self.ppm,self.shapes)
        self.view.draft=[];self.choose('Edit');self.changed(len(self.shapes)-1)
    def refresh(self,i):
        self.list.blockSignals(True);self.list.clear()
        for s in self.shapes:self.list.addItem(s['name'])
        self.list.blockSignals(False)
        self.count.setText(f'OUTLINES    /    {len(self.shapes)}')
        self.pick(min(i,len(self.shapes)-1));self.show_counts()
    def pick(self,i):
        self.sel=i;self.list.blockSignals(True);self.list.setCurrentRow(i);self.list.blockSignals(False)
        self.name.setEnabled(i>=0);self.name.setText(self.shapes[i]['name'] if i>=0 else '')
        self.stats();self.view.update()
    def stats(self):
        if self.sel<0:self.info.setText('Choose a piece to inspect its size.');return
        pts=np.float32(self.shapes[self.sel]['points']);w,h=np.ptp(pts,axis=0)
        self.info.setText(f'{w:.2f} × {h:.2f} mm   •   {len(pts)} points\n{cv.contourArea(pts)/100:.2f} cm²   •   perimeter {cv.arcLength(pts,True):.1f} mm')
    def rename(self):
        t=self.name.text().strip()
        if self.sel>=0 and self.sel<len(self.shapes) and t and self.shapes[self.sel]['name']!=t:
            self.record();self.shapes[self.sel]['name']=t;self.changed()
    def remove(self):
        if self.mark_mode():
            if not self.code.hasFocus():self.mark_action('delete')
            return
        if self.raw or self.sel<0 or self.name.hasFocus():return
        self.record();self.shapes.pop(self.sel);self.changed()
    def snapshot(self):
        link.ensure_ids(self.shapes)
        return (copy.deepcopy(self.shapes),self.sel)
    def record(self):
        self.undo.append(self.snapshot());self.undo=self.undo[-60:];self.redo.clear()
    def changed(self,i=None):
        self.dirty=True;self.refresh(self.sel if i is None else i)
    def back(self,redo=False):
        if self.raw:
            if self.picks and self.mode.currentIndex()!=0:self.picks.pop();self.mark_dirty();self.pick_hint();self.view.update()
            return
        if self.view.draft:
            self.view.draft.pop();self.view.update();return
        src,dst=(self.redo,self.undo) if redo else (self.undo,self.redo)
        if not src:return
        dst.append(self.snapshot());self.shapes,i=src.pop()
        if self.mark_mode():
            self.changed(i);self.sync_marks(self.mark_id);self.say('Marks restored.');return
        self.choose('Edit');self.changed(i)
        self.say('Outlines restored.')
    def ready(self):
        if not self.photos or not self.may_switch():return False
        self.remember();batch.complete(self.photos)
        self.view.update();return True
    def save(self):
        if not self.ready():return
        path=QFileDialog.getSaveFileName(self,'Save all photos and outlines','Pattern.fscan','Ferret Capture (*.fscan)')[0]
        if not path:return
        if not path.lower().endswith('.fscan'):path+='.fscan'
        try:
            batch.save_project(path,self.photos,self.active)
            self.dirty=False;self.say(f'Saved {len(self.photos)} photo(s)   •   '+Path(path).name)
        except Exception as ex:self.warn(ex)
    def collect(self):
        """All outlines ready to leave (outlines, their marks in words), or None."""
        if not self.ready():return None
        for i,item in enumerate(self.photos):
            d=item.data
            if batch.modified_cal(d) or not d['pieces']:
                if i!=self.active:self.switch_photo(i)
                task='Apply calibration or return to the saved outlines.' if d['cal'] else 'Apply a calibration.'
                if not batch.modified_cal(d):task='Detect or trace outlines, or remove this photo.'
                self.warn(f'Photo {i+1} ({item.name}) needs attention first. {task}')
                return None
        shapes=batch.combined(self.photos)
        marks=[m for s in shapes for m in s.get('marks',[])]
        a=sum(m['kind']=='fur' for m in marks);t=len(marks)-a;new=sum(not m['accepted'] for m in marks)
        text=f'{a} arrow'+('s' if a!=1 else '')+f' and {t} tick'+('s' if t!=1 else '')
        if new:text+=f' ({new} not checked yet, see Marks)'
        return shapes,text
    def send(self,then=None):
        """Hand every outline over to Ferret Pattern. `then` runs once they have arrived."""
        if self.sending:self.say('Ferret Pattern is still taking in what you sent before.');return
        # (when every photo was taken out, that is what Ferret Pattern has to know)
        got=self.collect() if self.photos or not (self.link and self.link.had) else ([],'no marks')
        if not got:return
        if self.link and self.link.gone():self.go_alone()
        opening=not self.link
        try:
            if opening:self.link=link.Link.open();self.name_window()
            n=self.link.send(self.photos)
        except Exception as ex:self.warn(ex);return
        self.sending=True;rev=self.rev
        self.say('Opening Ferret Pattern…' if opening else f'Sending {n} pieces to Ferret Pattern…')
        way=self.link
        def check(tries):
            # (when Ferret Pattern closes meanwhile, `listen` notices and the work counts as unsaved)
            if self.link is not way:return
            came=way.arrived()
            if came:
                # they are safe there, unless something changed here meanwhile
                self.sending=False
                if self.rev==rev:self.dirty=False
                self.show_counts()
                self.say(f'Ferret Pattern has the {n} pieces, with {got[1]}. Change them here and send again to update them there.')
                if then:way.stay() if self.dirty else then()
            elif came is False:
                self.sending=False;way.stay()
                self.warn('Ferret Pattern could not take the pieces: '+(way.why or 'it did not say why')+'.')
            else:
                if tries==20:self.say('Ferret Pattern takes the pieces as soon as the question that is open there is answered.')
                QTimer.singleShot(200,lambda:check(tries+1))
        check(0)
    def export(self):
        got=self.collect()
        if not got:return
        shapes,marks=got
        path,fmt=QFileDialog.getSaveFileName(self,'Export all outlines at measured size','Outlines',
            'SVG outlines (*.svg);;DXF millimetres (*.dxf);;Ferret Capture JSON (*.json)')
        if not path:return
        kind=Path(path).suffix.lower()[1:]
        if kind not in ['svg','dxf','json']:
            kind=fmt.split('*.')[1][:-1];path+='.'+kind
        try:
            text=e.export_data(shapes,kind)
            Path(path).write_text(text,encoding='utf-8')
            self.say(f'Exported {len(shapes)} outlines with {marks} from {len(self.photos)} photo(s) in mm   •   '+Path(path).name)
        except Exception as ex:self.warn(ex)

STYLE="""
QWidget {background:#303030;color:#e3e3e3;font:13px 'Segoe UI';}
QLabel,QCheckBox {background:transparent;}
QLabel#title {color:#ff791e;font-size:16px;font-weight:600;}
QLabel#cap {color:#e0e0e0;font-size:12px;font-weight:600;}
QLabel#sub {color:#aaaaaa;}
QLabel#hint {color:#bcbcbc;}
QLabel#status {background:#282828;color:#ffcf85;padding:6px 9px;font-size:12px;}
QPushButton,QComboBox,QDoubleSpinBox,QSpinBox,QLineEdit {background:#414141;border:1px solid #444;border-radius:5px;min-height:20px;padding:3px 9px;}
QDoubleSpinBox,QSpinBox,QLineEdit {background:#232323;padding:3px 6px;}
QPushButton:hover,QComboBox:hover {background:#505050;}
QPushButton:checked,QPushButton#primary {background:#466fb0;color:white;border-color:#466fb0;}
QPushButton#primary:hover {background:#537fbf;}
QPushButton:disabled,QPushButton#primary:disabled,QComboBox:disabled,QSpinBox:disabled,QDoubleSpinBox:disabled {background:#363636;color:#878787;border-color:#393939;}
QLabel:disabled,QCheckBox:disabled {color:#969696;}
QListWidget {border:1px solid #454545;background:#262626;outline:none;border-radius:3px;}
QListWidget::item {padding:5px 9px;}
QListWidget::item:selected {color:white;background:#466fb0;}
QTabWidget::pane {border:1px solid #414141;}
QTabBar::tab {width:94px;margin:3px 4px 6px 4px;padding:4px 0;background:#303030;color:#dddddd;border-radius:6px;}
QTabBar::tab:selected {background:#466fb0;color:white;}
QTabBar::tab:disabled {background:#373737;color:#999;}
QCheckBox {spacing:5px;}
QToolTip {background:#202020;color:white;}
"""
def main():
    test='--self-test' in sys.argv
    if test:os.environ['QT_QPA_PLATFORM']='offscreen'
    app=QApplication(sys.argv)
    app.setStyle('Fusion');app.setStyleSheet(STYLE)
    if test:
        win=Window()
        win.show();app.processEvents();app.processEvents()
        if win.src is not None or win.shapes or win.view.pm:sys.exit(5)
        win.new(e.demo(),'Fixture');app.processEvents()
        if len(win.shapes)!=4 or not (abs(np.ptp(win.shapes[1]['points'],axis=0)-[220,120])<1.5).all():sys.exit(2)
        for kind in ['svg','json','dxf']:e.export_data(win.shapes,kind)
        if len(sys.argv)>2:
            win.warn=lambda message: sys.exit(3)
            win.load(sys.argv[2])
            if not win.cal or win.cal['mode']!=4 or len(win.cal['points'])!=8 or not win.cal.get('automatic') or len(win.shapes)!=8:sys.exit(4)
            for kind in ['svg','json','dxf']:e.export_data(win.shapes,kind)
            win.tabs.setCurrentIndex(2);app.processEvents()
            if not win.mark_mode() or not any(m['kind']=='fur' for _,m in win.iter_marks()):sys.exit(7)
            win.mark_list.setCurrentRow(0);win.mark_action('keep')
            win.remember()
            combined=batch.combined(win.photos)
            if len(combined)!=12:sys.exit(6)
            for kind in ('svg','json','dxf'):e.export_data(combined,kind)
        sys.exit(0)
    args=sys.argv[1:];ferret=None;auto=False;parent=None
    if '--parent' in args:
        i=args.index('--parent');parent=args[i+1] if i+1<len(args) else None;del args[i:i+2]
    if '--ferret' in args:
        i=args.index('--ferret');ferret=args[i+1] if i+1<len(args) else None;del args[i:i+2]
        if ferret and not Path(ferret).is_dir():ferret=None
    edit='--auto-edit' in args
    if edit:args.remove('--auto-edit')
    if '--auto-send' in args:args.remove('--auto-send');auto=True
    win=Window(args,ferret,int(parent) if parent and parent.isdigit() else None)
    win.show()
    if auto:
        # check of the hand-over without a mouse: send the photo given
        def go():
            win.send()
            # --auto-edit: a change after sending, to check the question when closing
            if edit:QTimer.singleShot(4000,win.mark_dirty)
        QTimer.singleShot(1500,go)
    sys.exit(app.exec())
if __name__=='__main__':main()

