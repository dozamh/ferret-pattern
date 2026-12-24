"""Per-photo calibration, editable project files and combined geometry."""
from dataclasses import dataclass,field
from pathlib import Path
import json,tempfile,os,zipfile,copy,uuid
import numpy as np
import cv2 as cv
import engine as e
import ink

def new_id():return uuid.uuid4().hex

def ensure_ids(shapes):
    """Every outline keeps one id, so sending it again updates the same piece."""
    seen=set()
    for s in shapes:
        if not s.get('id') or s['id'] in seen:s['id']=new_id()
        seen.add(s['id'])

def overlap(a,b):
    """How far two outlines cover each other, 0 to 1."""
    a,b=np.asarray(a,float),np.asarray(b,float)
    lo=np.minimum(a.min(axis=0),b.min(axis=0));hi=np.maximum(a.max(axis=0),b.max(axis=0))
    if (np.minimum(a.max(axis=0),b.max(axis=0))<=np.maximum(a.min(axis=0),b.min(axis=0))).any():return 0.
    k=200/max(1e-6,(hi-lo).max())
    masks=[]
    for p in (a,b):
        m=np.zeros((204,204),np.uint8);cv.fillPoly(m,[np.int32(np.rint((p-lo)*k))+1],1);masks.append(m)
    return float((masks[0]&masks[1]).sum())/max(1,int((masks[0]|masks[1]).sum()))

def keep_known(old,new,H=None):
    """Outlines found again stay the same pieces: id, name and checked marks go along, so that
    Ferret Pattern updates them instead of starting over. H: from the old millimetres to the new."""
    ensure_ids(old)
    move=(lambda p:e.transform(p,H).tolist()) if H is not None else (lambda p:copy.deepcopy(p))
    pairs=sorted(((overlap(move(s['points']),t['points']),i,j) for i,s in enumerate(old) for j,t in enumerate(new)),reverse=True)
    done=set();taken=set()
    for much,i,j in pairs:
        if much<.5 or i in done or j in taken:continue
        done.add(i);taken.add(j)
        s,t=old[i],new[j]
        t.update(id=s['id'],name=s['name'])
        marks=[dict(m,points=move(m['points'])) for m in s.get('marks',[]) if m['accepted']]
        if marks:t['checked']=marks
    names={old[i]['name'] for i in done};n=0
    for j,t in enumerate(new):
        if j in taken:continue
        while t['name'] in names:
            n+=1;t['name']=f'Piece {n:02d}'
        names.add(t['name'])
    return new

def look_for_marks(img,ppm,shapes,again=False):
    """Arrows and ticks drawn on the pieces; what was checked by hand stays as it is."""
    todo=[s for s in shapes if again or 'marks' not in s or 'checked' in s]
    copies=[dict(points=s['points']) for s in todo]
    ink.suggest(img,ppm,copies)
    for s,t in zip(todo,copies):
        kept=s.pop('checked',None) or [m for m in s.get('marks',[]) if m['accepted']]
        s['marks']=kept+[m for m in t.get('marks',[]) if not any(ink.same(m,k) for k in kept)]
    return bool(todo)

@dataclass
class Photo:
    name:str
    png:bytes   # the picture as a file: JPEG, PNG or WebP
    data:dict
    source:str=''
    undo:list=field(default_factory=list)
    redo:list=field(default_factory=list)
    view:object=None
    note:str=''

    def image(self):
        a=cv.imdecode(np.frombuffer(self.png,np.uint8),cv.IMREAD_COLOR)
        if a is None:raise ValueError('Unreadable photo in session.')
        return a

def import_image(img,name,source='',raw=None):
    raw=raw or e.pack(img)
    found,cal,note=e.auto_reference(img)
    mode=cal['mode'] if cal else (0 if len(found)==4 else 4)
    draft=copy.deepcopy(cal) if cal else dict(mode=mode,width=800 if mode==0 else 85.6,
        height=600 if mode==0 else 53.98,points=[found[k] for k in (0,1,3,2)] if mode==0 else [])
    settings=[0,46,8,1.8] if mode==4 else [0,42,4,1]
    pieces=[]
    if cal:
        try:
            warp,ppm,valid=e.rectify(img,cal)
            pieces,_=e.detect(warp,ppm,valid,*settings)
            cal['automatic']=True
            look_for_marks(warp,ppm,pieces)
        except (ValueError,cv.error) as ex:
            cal=None; note=str(ex)
    data=dict(cal=cal,draft=draft,raw=cal is None,settings=settings,pieces=pieces,
              found=found,sample=None,sel=0 if pieces else -1)
    return Photo(name,raw,data,source,note=note)

def complete(photos):
    """Look for marks on every outline where nobody looked yet, before anything leaves."""
    for item in photos:
        d=item.data
        if d['cal'] and any('marks' not in s or 'checked' in s for s in d['pieces']):
            warp,ppm,_=e.rectify(item.image(),d['cal'])
            look_for_marks(warp,ppm,d['pieces'])

def entry(item):
    """All that is known about a photo but the picture itself, as one line."""
    return json.dumps(dict(item.data,name=item.name),ensure_ascii=False,allow_nan=False)

def modified_cal(data):
    cal,draft=data['cal'],data.get('draft')
    if not cal:return True
    if not data.get('raw') or not draft:return False
    return any(cal[k]!=draft[k] for k in ('mode','points','width','height'))

def combined(photos):
    """Translate each group in mm. Never rotate, scale or join independent scans."""
    dest=[];left=0.
    for i,photo in enumerate(photos,1):
        data=photo.data
        if modified_cal(data):raise ValueError(f'Photo {i} needs calibration. Apply or discard the pending changes.')
        shapes=data['pieces']
        if not shapes:raise ValueError(f'Photo {i} has no outlines. Detect or trace a piece, or remove the photo.')
        uid=dict(photo_id=data['uid']) if data.get('uid') else {}
        if len(photos)==1:return [dict(copy.deepcopy(s),**uid) for s in shapes]
        points=np.vstack([s['points'] for s in shapes])
        offset=np.array([left,0.])-points.min(axis=0)
        for s in shapes:
            dest.append(dict(name=f'{i:02d} / '+s['name'], photo=i, source=photo.name,
                             points=(np.array(s['points'])+offset).tolist()))
            dest[-1].update(uid)
            if s.get('id'):dest[-1]['id']=s['id']
            if s.get('marks'):
                dest[-1]['marks']=[dict(mark,points=(np.array(mark['points'])+offset).tolist()) for mark in s['marks']]
        left+=float(np.ptp(points[:,0]))+20.
    return dest

def save_project(path,photos,index):
    entries=[dict(item.data,name=item.name) for item in photos]
    manifest=json.dumps(dict(version=2,active=index,photos=entries),ensure_ascii=False,allow_nan=False)
    tmp=tempfile.NamedTemporaryFile(dir=Path(path).parent,delete=False)
    try:
        with tmp,zipfile.ZipFile(tmp,'w',allowZip64=True) as z:
            z.writestr('session.json',manifest)
            for i,item in enumerate(photos):z.writestr(f'photos/{i}.png',item.png)
        os.replace(tmp.name,path)
    finally:
        Path(tmp.name).unlink(missing_ok=True)

def restore(data,png,title='',old=False):
    """A photo from its notes and its picture; both are checked."""
    name=data.pop('name',title)
    if not isinstance(name,str):raise ValueError('Invalid image name.')
    item=Photo(name,png,data)
    image=item.image()
    if data['cal']:e.plane(image.shape,data['cal'])
    for shape in data['pieces']:
        if not all(ink.valid(m) for m in shape.get('marks',[])):raise ValueError('Invalid saved mark.')
        pts=np.asarray(shape['points'])
        if not isinstance(shape['name'],str) or pts.ndim!=2 or pts.shape[1]!=2 or len(pts)<3 or not np.isfinite(pts).all():
            raise ValueError('Invalid outline.')
    if old:
        data.update(raw=False,draft=copy.deepcopy(data['cal']),found=e.markers(image))
    draft=data['draft'];pts=draft['points']
    if draft['mode'] not in range(5) or (pts and (np.shape(pts)!=(len(pts),2) or not np.isfinite(pts).all())):
        raise ValueError('Invalid calibration points.')
    if not np.isfinite([draft['width'],draft['height']]).all() or len(data['settings'])!=4 or not np.isfinite(data['settings']).all():
        raise ValueError('Invalid settings.')
    data['found']={int(k):v for k,v in data.get('found',{}).items()}
    data['sel']=max(-1,min(int(data.get('sel',0)),len(data['pieces'])-1))
    return item

def load_project(path):
    result=[]
    with zipfile.ZipFile(path) as z:
        doc=json.loads(z.read('session.json'))
        old='photos' not in doc
        for i,data in enumerate([doc] if old else doc['photos']):
            result.append(restore(data,z.read('photo.png' if old else f'photos/{i}.png'),Path(path).stem,old))
    if not result:raise ValueError('Empty session.')
    return result,max(0,min(int(doc.get('active',0)),len(result)-1))

