"""The way to Ferret Pattern: a private folder that both programs watch. Whichever program opened
the other one made the folder. What is sent lies there until Ferret Pattern takes it."""
import json,os,subprocess,sys,tempfile,time
from pathlib import Path
import batch
from batch import ensure_ids,new_id
import engine as e

NOT_FOUND='Ferret Pattern was not found. Open this window from its Capture menu, or save a session to keep your work.'

def pattern_app():
    """Where Ferret Pattern is: beside this program, or in the project it is part of."""
    name='ferret-pattern.exe' if sys.platform=='win32' else 'ferret-pattern'
    said=os.environ.get('FERRET_PATTERN')
    if said and Path(said).is_file():return Path(said)
    me=Path(sys.executable if getattr(sys,'frozen',False) else __file__).resolve()
    for d in list(me.parents)[:6]:
        for f in (d/name,d/'target'/'release'/name,d/'target'/'debug'/name):
            if f.is_file():return f
    return None

def document(photos,cut=False,dropped=()):
    for item in photos:
        item.data.setdefault('uid',new_id())
        ensure_ids(item.data['pieces'])
    if photos:doc=json.loads(e.export_data(batch.combined(photos),'json'))
    else:doc=dict(format='ferret-capture-1',units='mm',outlines=[])
    doc['photo_ids']=[item.data['uid'] for item in photos]
    doc['dropped_ids']=sorted(dropped)
    # Ferret Pattern keeps these with the pieces, to open the photos here again
    doc['session']=[batch.entry(item) for item in photos]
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
    def may_come_front(self):
        """Windows only lets the program in front hand the front to another one."""
        if sys.platform=='win32':
            import ctypes
            ctypes.windll.user32.AllowSetForegroundWindow(self.pid)
    def gone(self):
        if sys.platform=='win32':return not self.h or self.k.WaitForSingleObject(self.h,0)==0
        try:os.kill(self.pid,0)
        except ProcessLookupError:return True
        except PermissionError:pass
        return False

class Link:
    def __init__(self,folder,program=None,made=False):
        self.folder=Path(folder);self.count=0;self.last=None
        self.program=program   # Ferret Pattern
        self.made=made         # this window opened it, and made the folder
        self.had=set()         # photos that Ferret Pattern has from here
        self.why=''
    @classmethod
    def open(cls):
        """Open Ferret Pattern from here."""
        exe=pattern_app()
        if not exe:raise FileNotFoundError(NOT_FOUND)
        folder=Path(tempfile.gettempdir())/f'ferret-capture-{os.getpid()}-{time.time_ns()//10**6}'
        folder.mkdir()
        no=subprocess.DEVNULL
        try:child=subprocess.Popen([str(exe),'--capture-from',str(folder)],stdin=no,stdout=no,stderr=no)
        except OSError:
            folder.rmdir();raise
        return cls(folder,Program(child.pid),True)
    def gone(self):
        return bool(self.program and self.program.gone())
    def picture(self,item):
        """The photo itself: once is enough, it never changes."""
        path=self.folder/f"photo-{item.data['uid']}.img"
        if path.exists():return
        if item.png[:4]==b'\x89PNG' and len(item.png)>3e6:
            # (sessions of older versions hold large copies)
            small=e.pack(item.image())
            if len(small)<len(item.png):item.png=small
        tmp=path.with_suffix('.half');tmp.write_bytes(item.png);os.replace(tmp,path)
    def send(self,photos):
        now={item.data.setdefault('uid',new_id()) for item in photos}
        doc=document(photos,dropped=self.had-now)
        for item in photos:self.picture(item)
        self.count+=1
        path=self.folder/f'send-{self.count:05d}.json'
        tmp=path.with_suffix('.part')
        # renamed when complete, so a half-written file is never read
        tmp.write_text(json.dumps(doc,ensure_ascii=False,allow_nan=False),encoding='utf-8')
        (self.folder/'no').unlink(missing_ok=True)
        os.replace(tmp,path)
        self.last=path;self.now=now
        if self.program:self.program.may_come_front()
        return len(doc['outlines'])
    def arrived(self):
        """None while it still lies there; then whether Ferret Pattern took it (else `why` not)."""
        if self.last is None or self.last.exists():return None
        self.last=None
        no=self.folder/'no'
        if no.exists():
            self.why=no.read_text(encoding='utf-8',errors='replace');no.unlink(missing_ok=True)
            return False
        self.had=self.now
        return True
    def to_open(self):
        """Photos that Ferret Pattern wants to have changed here: (photos, outline to show), or None."""
        try:doc=json.loads((self.folder/'open.json').read_text(encoding='utf-8'))
        except (OSError,ValueError):return None
        return doc['photos'],doc.get('pick','')
    def opened(self,taken=True):
        (self.folder/'open.json').unlink(missing_ok=True)
        if not taken:(self.folder/'kept').write_text('')
    def photo(self,given):
        """One of them, ready to work on."""
        png=(self.folder/f"photo-{given['uid']}.img").read_bytes()
        return batch.restore(json.loads(given['entry']),png)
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
        """Nobody reads there any more: the exchange folder goes, if nothing else is in it."""
        if self.last:self.last.unlink(missing_ok=True)
        for f in ('show','quit','stay','no','kept','open.json'):(self.folder/f).unlink(missing_ok=True)
        for f in self.folder.glob('photo-*.img'):f.unlink(missing_ok=True)
        try:self.folder.rmdir()
        except OSError:pass
    def flag(self,name):
        f=self.folder/name
        if not f.exists():return False
        try:f.unlink(missing_ok=True)
        except OSError:return False
        return True
