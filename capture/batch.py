"""Per-photo calibration, editable project files and combined geometry."""
from dataclasses import dataclass,field
from pathlib import Path
import json,tempfile,os,zipfile,copy
import numpy as np
import cv2 as cv
import engine as e
import ink

@dataclass
class Photo:
    name:str
    png:bytes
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

def import_image(img,name,source=''):
    ok,encoded=cv.imencode('.png',img)
    if not ok:raise ValueError('Could not store this photo.')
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
        except (ValueError,cv.error) as ex:
            cal=None; note=str(ex)
    data=dict(cal=cal,draft=draft,raw=cal is None,settings=settings,pieces=pieces,
              found=found,sample=None,sel=0 if pieces else -1)
    return Photo(name,encoded.tobytes(),data,source,note=note)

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

def load_project(path):
    result=[]
    with zipfile.ZipFile(path) as z:
        doc=json.loads(z.read('session.json'))
        old='photos' not in doc
        for i,data in enumerate([doc] if old else doc['photos']):
            name=data.pop('name',Path(path).stem)
            if not isinstance(name,str):raise ValueError('Invalid image name.')
            png=z.read('photo.png' if old else f'photos/{i}.png')
            item=Photo(name,png,data)
            image=item.image()
            if data['cal']:e.rectify(image,data['cal'])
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
            result.append(item)
    if not result:raise ValueError('Empty session.')
    return result,max(0,min(int(doc.get('active',0)),len(result)-1))

