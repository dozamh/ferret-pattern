"""Offscreen checks of the hand-over to Ferret Pattern."""
import os,json,tempfile
os.environ['QT_QPA_PLATFORM']='offscreen'
from pathlib import Path
import capture as c
import engine as e
app=c.QApplication([])
def fail(m):raise AssertionError(m)
with tempfile.TemporaryDirectory() as td:
    alone=c.Window();assert alone.link is None and not alone.sendbtn.isVisibleTo(alone)
    w=c.Window(ferret=td);w.confirm=lambda m:True;w.ask_keep=lambda *a:'drop';w.warn=fail
    w.show();app.processEvents()
    assert w.sendbtn.isVisibleTo(w) and not w.sendbtn.isEnabled()
    w.new(e.demo(),'Demo');app.processEvents()
    w.tabs.setCurrentIndex(2);w.mark_action('photo')
    def got():
        fs=sorted(Path(td).glob('*.json'));assert len(fs)==1,fs
        d=json.loads(fs[0].read_text(encoding='utf-8'));assert not w.link.arrived()
        fs[0].unlink();assert w.link.arrived()
        assert not list(Path(td).glob('*.part'))
        return d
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
    w.save();w.load(path);w.new(e.demo(),'Second');w.tabs.setCurrentIndex(2);w.mark_action('photo');w.send();d=got()
    assert [o['id'] for o in d['outlines']][:3]==ids[1:] and len(d['photo_ids'])==2 and len({o['id'] for o in d['outlines']})==7
    (Path(td)/'show').write_text('');w.listen();assert not (Path(td)/'show').exists()
    # closing: what it asks, and when it does not ask at all
    import time
    def until(f,s=6):
        t=time.time()
        while not f() and time.time()-t<s:app.processEvents();time.sleep(.02)
        assert f()
    def take():
        for f in Path(td).glob('*.json'):f.unlink()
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
    import subprocess,sys
    p=subprocess.Popen([sys.executable,'-c','input()'],stdin=subprocess.PIPE)
    v=c.Window(ferret=td,parent=p.pid);v.warn=fail;v.show();v.new(e.demo(),'Demo');app.processEvents()
    v.ask_keep=lambda before,text:asked.append((before,text)) or 'cancel'
    v.listen();assert v.link and v.isVisible()
    p.communicate(b'\n');v.listen();assert v.link is None and v.isVisible() and not v.sendbtn.isVisibleTo(v) and 'not saved' in asked[-1][1]
    v.ask_keep=lambda *a:'drop';assert v.close()
    # no work: closes at once
    u=c.Window(ferret=td);u.ask_keep=lambda *a:fail('asked for nothing');u.show();quit_.write_text('');u.listen();assert not u.isVisible() and not stay.exists()
    alone.ask_keep=lambda *a:fail('asked for nothing');alone.close()
print('PASS: hand-over, stable ids, updates, sessions, several photos, closing.')
