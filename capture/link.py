"""Hand-over to Ferret Pattern: a private folder that Ferret Pattern made and watches."""
import json,os,sys,uuid
from pathlib import Path
import batch
import engine as e

def new_id():return uuid.uuid4().hex

def ensure_ids(shapes):
    """Every outline keeps one id, so sending it again updates the same piece."""
    seen=set()
    for s in shapes:
        if not s.get('id') or s['id'] in seen:s['id']=new_id()
        seen.add(s['id'])

def document(photos,cut=False):
    for item in photos:
        item.data.setdefault('uid',new_id())
        ensure_ids(item.data['pieces'])
    doc=json.loads(e.export_data(batch.combined(photos),'json'))
    doc['photo_ids']=[item.data['uid'] for item in photos]
    doc['includes_allowance']=bool(cut)
    return doc

class Program:
    """Another running program, by its number. The handle is taken once, so a number that is
    used again later is not mistaken for it."""
    def __init__(self,pid):
        self.pid=pid;self.h=None
        if sys.platform=='win32':
            import ctypes
            self.k=ctypes.WinDLL('kernel32')
            self.k.OpenProcess.restype=ctypes.c_void_p
            self.k.WaitForSingleObject.argtypes=[ctypes.c_void_p,ctypes.c_uint32]
            self.h=self.k.OpenProcess(0x00100000,False,pid)
    def gone(self):
        if sys.platform=='win32':return not self.h or self.k.WaitForSingleObject(self.h,0)==0
        try:os.kill(self.pid,0)
        except ProcessLookupError:return True
        except PermissionError:pass
        return False

class Link:
    def __init__(self,folder):
        self.folder=Path(folder);self.count=0;self.last=None
    def send(self,photos):
        doc=document(photos)
        self.count+=1
        path=self.folder/f'send-{self.count:05d}.json'
        tmp=path.with_suffix('.part')
        # renamed when complete, so a half-written file is never read
        tmp.write_text(json.dumps(doc,ensure_ascii=False,allow_nan=False),encoding='utf-8')
        os.replace(tmp,path)
        self.last=path
        return len(doc['outlines'])
    def arrived(self):
        return self.last is not None and not self.last.exists()
    def wants_front(self):
        return self.flag('show')
    def wants_quit(self):
        """Ferret Pattern is closing and asks this window to close first."""
        return self.flag('quit')
    def stay(self):
        """The person goes on working here: Ferret Pattern stays open."""
        try:(self.folder/'stay').write_text('')
        except OSError:pass
    def tidy(self):
        """Ferret Pattern is gone: its exchange folder goes too, if nothing is left in it."""
        for f in ('show','quit','stay'):(self.folder/f).unlink(missing_ok=True)
        try:self.folder.rmdir()
        except OSError:pass
    def flag(self,name):
        f=self.folder/name
        if not f.exists():return False
        f.unlink(missing_ok=True)
        return True
