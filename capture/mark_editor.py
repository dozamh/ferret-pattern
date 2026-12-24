"""Review suggestions and draw piece-local marks on the corrected photograph."""
import math
import numpy as np
import cv2 as cv
from PySide6.QtCore import Qt,QPointF
from PySide6.QtGui import QColor,QPen
from PySide6.QtWidgets import QListWidget,QLineEdit
import ink

def point(v):return QPointF(float(v[0]),float(v[1]))

def xy(p):return np.array([p.x(),p.y()])

def distance(p,s):
    a,b=s
    u=b-a
    proj=np.clip(np.dot(u,p-a)/max(.001,np.dot(u,u)),0,1)
    return np.linalg.norm(p-a-u*proj)

class MarkEditor:
    def setup_marks(self,v,label,row,button):
        self.mark_id=None;self.gesture=None;self.draw_kind=None
        self.mark_title=label('Marks','cap')
        v.addWidget(self.mark_title)
        v.addWidget(label('Review the dashed suggestions. Only accepted marks export.','hint'))
        self.draw_buttons={}
        for kind,name in [('fur','Draw arrow'),('tick','Draw tick')]:
            b=button(name,lambda k=kind:self.start_draw(k));b.setCheckable(True);self.draw_buttons[kind]=b
        v.addLayout(row(*self.draw_buttons.values()))
        self.mark_list=QListWidget();self.mark_list.setMinimumHeight(110)
        self.mark_list.currentRowChanged.connect(self.choose_mark)
        v.addWidget(self.mark_list,1)
        self.code=QLineEdit();self.code.setMaxLength(12)
        self.code.setPlaceholderText('Optional matching code, e.g. A1')
        self.code.editingFinished.connect(self.finish_code);v.addWidget(self.code)
        self.reverse_btn=button('Reverse',lambda:self.mark_action('flip'))
        self.keep_btn=button('Accept',lambda:self.mark_action('keep'),'primary')
        self.delete_btn=button('Remove',lambda:self.mark_action('delete'))
        v.addLayout(row(self.keep_btn,self.reverse_btn,self.delete_btn))
        v.addLayout(row(button('Accept photo',lambda:self.mark_action('photo')),button('Re-scan ink',self.rescan)))
        v.addWidget(label('Give matching ticks the same code. Drag endpoints to adjust or the line to move.','sub'))

    def iter_marks(self):
        for i,s in enumerate(self.shapes):
            for j,m in enumerate(s.get('marks',[])):
                yield (i,j),m

    def current_mark(self):
        if self.mark_id is None:return None
        i,j=self.mark_id
        if i>=len(self.shapes) or j>=len(self.shapes[i].get('marks',[])):return None
        return self.shapes[i]['marks'][j]

    def mark_mode(self):
        return self.tabs.currentIndex()==2 and not self.raw

    def enter_marks(self):
        self.choose('Marks')
        self.draw_kind=None;self.gesture=None
        self.rescan(missing=True)
        self.say('Dashed marks need review. Accepted arrows are blue and ticks are yellow. Remove false detections with Delete.')

    def rescan(self,missing=False):
        if not missing:
            if any(True for _ in self.iter_marks()) and not self.confirm('Replace pending suggestions on this photo? Accepted marks and edits will be kept.'):return
            self.record()
        targets=[s for s in self.shapes if not missing or 'marks' not in s]
        copies=[dict(points=s['points']) for s in targets]
        try:ink.suggest(self.warp,self.ppm,copies)
        except Exception as ex:self.warn(str(ex));return
        for s,t in zip(targets,copies):
            kept=[m for m in s.get('marks',[]) if m['accepted']]
            new=[]
            for proposal in t.get('marks',[]):
                if not any(m['kind']==proposal['kind'] and
                        (math.dist(m['points'][0],proposal['points'][0])<4 or
                        math.dist(m['points'][1],proposal['points'][1])<4) for m in kept):
                    new.append(proposal)
            s['marks']=kept+new
        if targets:self.mark_dirty()
        self.sync_marks()

    def sync_marks(self,key=None):
        self.mark_list.blockSignals(True);self.mark_list.clear()
        self.keys=[];pending=0
        for ident,mark in self.iter_marks():
            self.keys.append(ident)
            kind='Fur arrow' if mark['kind']=='fur' else 'Tick'
            state='OK' if mark['accepted'] else '?'
            pending+=int(not mark['accepted'])
            self.mark_list.addItem(f"{state:3}   {self.shapes[ident[0]]['name']}   ·   {kind}  {mark.get('label','')}")
        self.mark_title.setText(f'{len(self.keys)} marks    /    {pending} to review')
        idx=self.keys.index(key) if key in self.keys else -1
        self.mark_list.setCurrentRow(idx);self.mark_list.blockSignals(False)
        self.choose_mark(idx)

    def choose_mark(self,idx):
        self.mark_id=self.keys[idx] if 0<=idx<len(self.keys) else None
        m=self.current_mark()
        if m:self.pick(self.mark_id[0])
        self.code.setEnabled(bool(m and m['kind']=='tick'))
        self.code.setText(m.get('label','') if m else '')
        self.reverse_btn.setEnabled(bool(m and m['kind']=='fur'))
        self.keep_btn.setEnabled(bool(m))
        self.keep_btn.setText('Unaccept' if m and m['accepted'] else 'Accept')
        self.delete_btn.setEnabled(bool(m))
        self.start_draw(None);self.view.update()

    def start_draw(self,k):
        self.gesture=None
        self.draw_kind=None if self.draw_kind==k else k
        for kind,b in self.draw_buttons.items():b.setChecked(self.draw_kind==kind)
        if self.draw_kind:
            self.hint.setText('Drag from the tail toward the fur tip.' if k=='fur' else 'Drag from the edge toward the inside of the piece.')
        elif self.mark_mode():self.hint.setText('Click a mark to select   ·   Drag to correct   ·   Delete removes   ·   Esc cancels')

    def finish_code(self):
        m=self.current_mark()
        if not self.mark_mode() or not m or m['kind']!='tick':return
        value=self.code.text().strip()
        if m.get('label','')==value:return
        self.record();m.update(label=value,accepted=True)
        self.dirty=True;self.sync_marks(self.mark_id)

    def mark_action(self,op):
        if not self.mark_mode():return
        m=self.current_mark();key=self.mark_id
        if op=='photo':
            if not self.keys:return
            if not self.confirm('Accept every suggestion on this photo, including all arrows and ticks?'):return
            self.record()
            for _,item in self.iter_marks():item['accepted']=True
        elif not m:return
        else:
            self.record()
            if op=='delete':
                self.shapes[key[0]]['marks'].pop(key[1]);key=None
            elif op=='flip' and m['kind']=='fur':
                m['points'].reverse();m['accepted']=True
            elif op=='keep':m['accepted']=not m['accepted']
        self.dirty=True;self.sync_marks(key)

    def owner(self,p):
        if not self.shapes:return None
        hits=[cv.pointPolygonTest(np.float32(s['points']),tuple(map(float,p)),True) for s in self.shapes]
        i=int(np.argmax(hits))
        return i if hits[i]>=-3 else None

    def mark_press(self,ev,m,u):
        if ev.button()==Qt.RightButton:self.start_draw(None);self.view.update();return
        if self.draw_kind:
            owner=self.owner(u)
            if owner is None:self.say('Start on or just inside a piece.');return
            self.gesture=('add',owner,np.array(u),np.array([u,u]));return
        hits=[(distance(m,self.view.pos(mark['points'])),key) for key,mark in self.iter_marks()]
        if hits and min(hits)[0]<10:
            key=min(hits)[1]
            self.mark_list.setCurrentRow(self.keys.index(key))
            pts=np.array(self.current_mark()['points'])
            ds=np.linalg.norm(self.view.pos(pts)-m,axis=1)
            self.gesture=('edit',int(ds.argmin()) if min(ds)<7 else -1,np.array(u),pts)
        else:
            self.mark_list.setCurrentRow(-1)
            owner=self.owner(u)
            if owner is not None:self.pick(owner)

    def tentative(self,u):
        mode,i,start,pts=self.gesture
        out=pts.copy()
        if mode=='add':out[1]=u
        elif i<0:out+=u-start
        else:out[i]=u
        return out

    def mark_release(self,ev):
        if not self.gesture:return
        mode,i,start,pts=self.gesture
        end=self.view.world(xy(ev.position()))
        new=self.tentative(end);self.gesture=None;self.view.update()
        if np.linalg.norm(self.view.pos(end)-self.view.pos(start))<2:return
        if math.dist(*new)<.5:self.say('Drag at least 0.5 mm to create a mark.');return
        owner=i if mode=='add' else self.mark_id[0]
        if any(cv.pointPolygonTest(np.float32(self.shapes[owner]['points']),tuple(map(float,p)),True)<-3 for p in new):
            self.say('Keep the mark on its piece. Zoom in for a closer adjustment.');return
        self.record()
        if mode=='add':
            marks=self.shapes[owner].setdefault('marks',[])
            marks.append(dict(kind=self.draw_kind,points=new.tolist(),accepted=True,label=''))
            key=(owner,len(marks)-1)
        else:
            key=self.mark_id;self.current_mark().update(points=new.tolist(),accepted=True)
        self.dirty=True;self.sync_marks(key)
        self.say('Edited mark accepted. Ctrl+Z undoes the change.')

    def draw_marks(self,p):
        review=self.mark_mode()
        p.save();p.setBrush(Qt.NoBrush)
        def stroke(pts,kind,selected,accepted,code):
            x,y=self.view.pos(pts)
            col=QColor('#76caff' if kind=='fur' else '#ffda60')
            if selected:col=QColor('#ff8e36')
            if kind=='tick' and np.linalg.norm(y-x)<8:
                y=x+8*(y-x)/max(1.e-6,np.linalg.norm(y-x))
            parts=[(x,y)]
            if kind=='fur':
                u=(x-y)/max(.001,np.linalg.norm(x-y));v=np.array([-u[1],u[0]])
                l=np.clip(np.linalg.norm(x-y)*.22,8,20)
                parts.extend([(y,y+l*(u+sign*.5*v)) for sign in (-1,1)])
            for colour,width in [(QColor('#bb151515'),4.5),(col,2.4)]:
                for k,(a,b) in enumerate(parts):
                    pen=QPen(colour,width,Qt.SolidLine,Qt.RoundCap)
                    if not accepted and k==0:pen.setDashPattern([7/width,4/width])
                    p.setPen(pen);p.drawLine(point(a),point(b))
            if selected:
                p.setBrush(col);p.setPen(QPen(QColor('#252525'),1))
                for xy0 in self.view.pos(pts):p.drawEllipse(point(xy0),4.8,4.8)
                p.setBrush(Qt.NoBrush)
            if code:
                for cc,off in [('#202020',[6,1]),('#fff5c4',[5,0])]:
                    p.setPen(QColor(cc));p.drawText(point(y+off),code)
        for key,m in self.iter_marks():
            if not review and not m['accepted']:continue
            selected=review and key==self.mark_id
            pts=m['points']
            if selected and self.gesture and self.gesture[0]=='edit':pts=self.tentative(self.view.world(self.view.mouse))
            stroke(pts,m['kind'],selected,m['accepted'],m.get('label',''))
        if review and self.gesture and self.gesture[0]=='add':
            stroke(self.tentative(self.view.world(self.view.mouse)),self.draw_kind,True,True,'')
        p.restore()

