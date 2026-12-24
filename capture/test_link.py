"""Offscreen checks of the hand-over to Ferret Pattern."""
import os,json,tempfile
os.environ['QT_QPA_PLATFORM']='offscreen'
from pathlib import Path
import capture as c
import link,subprocess,sys,time
import engine as e
app=c.QApplication([])
def fail(m):raise AssertionError(m)
with tempfile.TemporaryDirectory() as td:
    alone=c.Window();assert alone.link is None and alone.sendbtn.isVisibleTo(alone) and not alone.sendbtn.isEnabled()
    w=c.Window(ferret=td);w.confirm=lambda m:True;w.ask_keep=lambda *a:'drop';w.warn=fail
    w.show();app.processEvents()
    assert w.sendbtn.isVisibleTo(w) and not w.sendbtn.isEnabled()
    w.new(e.demo(),'Demo');app.processEvents()
    def got(w=w,td=td):
        fs=sorted(Path(td).glob('send-*.json'));assert len(fs)==1,fs
        d=json.loads(fs[0].read_text(encoding='utf-8'));assert w.link.arrived() is None
        assert len(d['session'])==len(d['photo_ids']) and all((Path(td)/f'photo-{i}.img').is_file() for i in d['photo_ids'])
        fs[0].unlink();until(lambda:not w.sending)
        assert not list(Path(td).glob('*.part')) and not list(Path(td).glob('*.half'))
        return d
    import time
    def until(f,s=6):
        t=time.time()
        while not f() and time.time()-t<s:app.processEvents();time.sleep(.02)
        assert f()
    # the Marks tab was never opened: arrows and ticks go along all the same
    w.send();a=got()
    assert len(a['outlines'])==4 and len(a['photo_ids'])==1 and all(o['photo_id']==a['photo_ids'][0] for o in a['outlines'])
    assert sum(m['kind']=='fur' for o in a['outlines'] for m in o['marks'])==4
    ids=[o['id'] for o in a['outlines']];assert len(set(ids))==4
    # an edit, its undo and a removed outline keep the other ids
    w.tabs.setCurrentIndex(1);w.pick(1);w.name.setText('Sleeve');w.rename();w.send();b=got()
    assert [o['id'] for o in b['outlines']]==ids and b['outlines'][1]['name']=='Sleeve'
    w.back();w.send();assert [o['id'] for o in got()['outlines']]==ids
    w.pick(0);w.remove();w.send();assert [o['id'] for o in got()['outlines']]==ids[1:]
    # ids survive the session file, and two photos keep theirs apart
    path=str(Path(td)/'s.fscan');c.QFileDialog.getSaveFileName=lambda *x:(path,'')
    w.save();w.load(path);w.new(e.demo(),'Second');w.send();d=got()
    assert [o['id'] for o in d['outlines']][:3]==ids[1:] and len(d['photo_ids'])==2 and len({o['id'] for o in d['outlines']})==7
    (Path(td)/'show').write_text('');w.listen();assert not (Path(td)/'show').exists()
    # closing: what it asks, and when it does not ask at all
    def take():
        for f in Path(td).glob('send-*.json'):f.unlink()
    asked=[]
    def answer(a):
        def ask(before,text):asked.append((before,text));return a
        w.ask_keep=ask
    stay=Path(td)/'stay';quit_=Path(td)/'quit'
    w.dirty=True;text=w.unsaved();assert '7 outlines from 2 photos' in text and 'Ferret Pattern' in text,text
    answer('cancel');assert not w.close() and w.isVisible() and asked[-1][0]=='closing'
    # Ferret Pattern asks: cancelling keeps both open
    quit_.write_text('');w.listen();assert stay.exists() and not quit_.exists() and w.isVisible();stay.unlink()
    # sent and arrived: nothing left to ask about
    w.send();assert w.dirty;take();until(lambda:not w.dirty);n=len(asked);assert w.unsaved()=='' and w.discard() and len(asked)==n
    # a change while the pieces are on their way is not forgotten
    w.send();w.mark_dirty();take();until(lambda:not w.sending);assert w.dirty
    # Save session from the question
    answer('save');assert w.discard() and not w.dirty
    # Send from the question: closes by itself once they have arrived
    w.dirty=True;answer('send');quit_.write_text('');w.listen();assert w.isVisible() and not stay.exists()
    take();until(lambda:not w.isVisible());assert not stay.exists()
    # Ferret Pattern is gone (closed or crashed): asks, without Send, and works on alone
    p=subprocess.Popen([sys.executable,'-c','input()'],stdin=subprocess.PIPE)
    v=c.Window(ferret=td,parent=p.pid);v.warn=fail;v.show();v.new(e.demo(),'Demo');app.processEvents()
    v.ask_keep=lambda before,text:asked.append((before,text)) or 'cancel'
    v.listen();assert v.link and v.isVisible()
    p.communicate(b'\n');v.listen();assert v.link is None and v.isVisible() and 'not saved' in asked[-1][1]
    v.ask_keep=lambda *a:'drop';assert v.close()
    # no work: closes at once
    u=c.Window(ferret=td);u.ask_keep=lambda *a:fail('asked for nothing');u.show();quit_.write_text('');u.listen();assert not u.isVisible() and not stay.exists()
    alone.ask_keep=lambda *a:fail('asked for nothing');alone.close()

def look(w,s=6,f=lambda:True):
    t=time.time()
    while time.time()-t<s:
        app.processEvents();time.sleep(.02)
        if f():return
    assert f()
def given(td,doc,pick='',only=None):
    """What Ferret Pattern writes when these photos are to be changed."""
    l=[dict(uid=u,entry=s) for u,s in zip(doc['photo_ids'],doc['session']) if only is None or u in only]
    (Path(td)/'open.json').write_text(json.dumps(dict(photos=l,pick=pick)),encoding='utf-8')
# there and back: the photos of a project open again as they were, and stay the same pieces
with tempfile.TemporaryDirectory() as td:
    w=c.Window(ferret=td);w.warn=fail;w.confirm=lambda m:True;w.ask_keep=lambda *a:fail('asked');w.show()
    w.new(e.demo(),'One');w.new(e.demo(),'Two');w.send();a=got(w,td);w.close()
    ids=[o['id'] for o in a['outlines']]
    w=c.Window(ferret=td);w.warn=fail;w.confirm=lambda m:True;w.ask_keep=lambda *a:fail('asked');w.show()
    given(td,a,pick=ids[5]);look(w,f=lambda:bool(w.photos))
    assert [p.name for p in w.photos]==['One','Two'] and w.active==1 and w.shapes[w.sel]['id']==ids[5] and not w.dirty
    assert not (Path(td)/'open.json').exists() and not (Path(td)/'kept').exists()
    w.send();b=got(w,td);assert b['outlines']==a['outlines'] and b['photo_ids']==a['photo_ids'] and not b['dropped_ids']
    # finding the outlines again, also with another calibration, keeps the pieces, their names and checked marks
    w.pick(1);w.name.setText('Sleeve');w.rename();sid=w.shapes[w.sel]['id']
    w.tabs.setCurrentIndex(2);w.mark_list.setCurrentRow(0);w.mark_action('flip');marked=w.current_mark()['points']
    w.tabs.setCurrentIndex(1);w.eps.setValue(1.7);w.run()
    s=next(s for s in w.shapes if s['id']==sid);assert s['name']=='Sleeve' and {s['id'] for s in w.shapes}==set(ids[4:]),w.shapes
    assert any(m['accepted'] and m['points']==marked for s in w.shapes for m in s['marks'])
    w.back();assert {s['id'] for s in w.shapes}==set(ids[4:])
    size=e.np.ptp(next(s for s in w.shapes if s['id']==sid)['points'],axis=0)
    w.tabs.setCurrentIndex(0);w.w.setValue(1000);w.h.setValue(750);w.apply()
    s=next(s for s in w.shapes if s['id']==sid);assert s['name']=='Sleeve' and e.np.allclose(e.np.ptp(s['points'],axis=0),size*1.25,atol=3)
    assert sum(m['accepted'] for s in w.shapes for m in s['marks'])==1,[(s['name'],s['id'][:4],s['marks']) for s in w.shapes]
    # a photo that is taken out is named, so that its pieces go there too
    w.switch_photo(0);w.remove_photo();w.send();d=got(w,td);assert d['photo_ids']==a['photo_ids'][1:] and d['dropped_ids']==a['photo_ids'][:1]
    w.send();assert not got(w,td)['dropped_ids']
    w.remove_photo();assert not w.photos and w.sendbtn.isEnabled();w.send();d=got(w,td);assert d['outlines']==[] and d['dropped_ids']==a['photo_ids'][1:] and not w.sendbtn.isEnabled()
    # only the piece to show: nothing is opened anew
    w.new(e.demo(),'Three');w.send();t=got(w,td);given(td,t,pick=t['outlines'][2]['id'],only=[]);look(w,f=lambda:not (Path(td)/'open.json').exists());assert w.sel==2 and w.photos[0].name=='Three'
    # work that is not sent yet is asked about, and kept
    asked=[];w.ask_keep=lambda *a:asked.append(a) or 'cancel';w.mark_dirty();given(td,a);look(w,f=lambda:(Path(td)/'kept').exists())
    assert len(asked)==1 and w.photos[0].name=='Three' and not (Path(td)/'open.json').exists();(Path(td)/'kept').unlink()
    # or sent first; the photos open once it arrived
    w.ask_keep=lambda *a:'send';given(td,a);look(w,f=lambda:w.sending);got(w,td);look(w,f=lambda:w.photos[0].name=='One');assert len(w.photos)==2
    # refused: the reason shows, and the work still counts as unsaved
    told=[];w.warn=told.append;w.mark_dirty();w.send();(Path(td)/'no').write_text('Ear: crossed',encoding='utf-8')
    for f in Path(td).glob('send-*'):f.unlink()
    look(w,f=lambda:not w.sending);assert w.dirty and 'Ear: crossed' in told[0]
    # a damaged picture does not cost what is open here
    (Path(td)/'photo-abc.img').write_bytes(b'x');(Path(td)/'open.json').write_text(json.dumps(dict(photos=[dict(uid='abc',entry=a['session'][0])],pick='')));w.ask_keep=lambda *a:'drop'
    look(w,f=lambda:len(told)==2);assert len(w.photos)==2 and (Path(td)/'kept').exists()
    # Ferret Pattern ends before it took the pieces: they count as unsaved, and nothing stays behind
    p=subprocess.Popen([sys.executable,'-c','input()'],stdin=subprocess.PIPE);w.link.program=link.Program(p.pid);w.ask_keep=lambda *a:'cancel'
    w.send();p.communicate(b'\n');look(w,f=lambda:w.link is None);assert w.dirty and not w.sending and not Path(td).exists()
    w.ask_keep=lambda *a:'drop';w.close();Path(td).mkdir()
# on its own it opens Ferret Pattern (here a stand-in that only waits)
class Popen(subprocess.Popen):
    def __init__(self,args,**k):self.said=args;super().__init__([sys.executable,'-c','input()'],stdin=subprocess.PIPE)
opened=[]
link.pattern_app=lambda:Path('ferret-pattern')
real=link.subprocess.Popen;link.subprocess.Popen=lambda *a,**k:opened.append(Popen(*a,**k)) or opened[-1]
w=c.Window();w.warn=fail;w.ask_keep=lambda *a:fail('asked');w.show();w.new(e.demo(),'Alone');w.send()
folder=w.link.folder;assert opened[0].said[1:]==['--capture-from',str(folder)]
got(w,folder);assert not w.dirty
opened[0].communicate(b'\n');look(w,f=lambda:w.link is None);assert w.isVisible() and not folder.exists() and w.sendbtn.isEnabled()
w.mark_dirty();w.send();assert len(opened)==2;folder=w.link.folder;got(w,folder);w.close();assert not w.isVisible() and not folder.exists()
link.subprocess.Popen=real;opened[1].communicate(b'\n')
print('PASS: hand-over, stable ids, updates, sessions, several photos, there and back, refusals, closing, starting alone.')
