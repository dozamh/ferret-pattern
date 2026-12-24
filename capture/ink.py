"""Dark-ink direction and registration mark proposals. All public geometry uses mm."""
import cv2 as cv
import numpy as np
import math

def crop(img,ppm,shape):
    polygon=np.int32(np.rint(np.array(shape['points'])*ppm))
    x,y,w,h=cv.boundingRect(polygon)
    if x+w<=0 or y+h<=0:return None
    off=np.array([max(0,x-4),max(0,y-4)])
    patch=img[off[1]:y+h+4,off[0]:x+w+4]
    if not patch.size or ppm<.35:return None
    gray=cv.cvtColor(patch,cv.COLOR_BGR2GRAY)
    mask=np.zeros(gray.shape,np.uint8)
    cv.fillPoly(mask,[polygon-off.astype('int32')],255)
    dist=cv.distanceTransform(mask,cv.DIST_L2,5)
    base=cv.blur(gray,(max(9,int(ppm*8)),)*2)
    ink=np.uint8((gray<np.minimum(125,.63*base)) & (dist>0))*255
    return ink,dist,off


def arrows(mask,dist,ppm):
    inner=mask.copy()
    inner[dist<3*ppm]=0
    # Corners of stroke clusters supply plausible tips, including rounded pen turns.
    spread=max(1,round(ppm*4.3))
    blob=cv.morphologyEx(inner,cv.MORPH_CLOSE,cv.getStructuringElement(cv.MORPH_ELLIPSE,(2*spread+1,)*2))
    tips=[]
    for c in cv.findContours(blob,cv.RETR_EXTERNAL,cv.CHAIN_APPROX_SIMPLE)[0]:
        if cv.arcLength(c,True)<ppm*24:continue
        for p in cv.approxPolyDP(c,max(1.5,ppm*1.65),True)[:,0]:
            if dist[p[1],p[0]]>8*ppm:tips.append(p)
    if not tips:return []
    gap=cv.distanceTransform(255-inner,cv.DIST_L2,3)
    angles=np.radians(np.arange(0,360,3))
    dirs=np.stack((np.cos(angles),np.sin(angles)),axis=1)
    def scan(p,directions,radii):
        xy=p+directions[:,None]*radii[None,:,None]*ppm
        return cv.remap(gap,np.float32(xy),None,cv.INTER_LINEAR,borderMode=cv.BORDER_CONSTANT,borderValue=100)/ppm
    scores=[]
    _,components=cv.connectedComponents(inner)
    inkpixels=np.column_stack(np.where(mask))[:,::-1]
    for p in tips[:350]:
        rays=scan(p,dirs,np.arange(2.,26.))
        # Test for pairs of strokes meeting at the leading end of a shaft.
        support=np.clip((2.0-rays)/1.5,0,1)
        quality=support[:,:8].mean(axis=1)*.7+support[:,8:15].mean(axis=1)*.3
        peaks=np.where((quality>=.56)&(quality>=np.roll(quality,1))&(quality>np.roll(quality,-1)))[0]
        if len(peaks)<2:continue
        for a in peaks:
            for b in peaks:
                delta=(b-a)%120
                if not 9<=delta<=35:continue
                mid=(a+delta//2)%120
                if np.max(np.delete(quality,(mid+np.arange(-22,23))%120))>.72:continue
                if support[(mid+60)%120,:9].mean()>.32:continue
                if min(quality[a],quality[b])<.61:continue
                # Gap between the nib and the shaft is common on wrinkled tape.
                candidates=(mid+np.arange(-min(6,delta//3),min(6,delta//3)+1))%120
                radii=np.arange(5.,195.,1.)
                gaps=scan(p,dirs[candidates],radii)
                for idx,ds in zip(candidates,gaps):
                    hit=ds<np.minimum(5.,1.65+.025*radii)
                    # Only score the shaft once the two arms have diverged.
                    start=np.where(hit&(radii>=13)&(radii<46))[0]
                    if not len(start):continue
                    runs=np.split(np.where(hit)[0],np.where(np.diff(np.where(hit)[0])>11)[0]+1)
                    for run in runs:
                        if not len(run) or radii[run[0]]>46:continue
                        length=radii[run[-1]]
                        if length<26 or hit[run[0]:run[-1]+1].mean()<.59:continue
                        active=(radii>=14)&(radii<=length)
                        count=int(hit[active].sum())
                        if count<19:continue
                        end=p+dirs[idx]*length*ppm
                        if cv.getRectSubPix(dist,(1,1),tuple(map(float,end)))[0,0]<2*ppm:continue
                        if quality[a]+quality[b]<1.52:continue
                        if delta>25 and min(quality[a],quality[b])<.86:continue
                        sample=np.rint(np.linspace(p,end,15)).astype(int)
                        if np.any(sample<0) or (sample[:,0]>=dist.shape[1]).any() or (sample[:,1]>=dist.shape[0]).any():continue
                        depth=dist[sample[:,1],sample[:,0]]/ppm
                        if depth.min()<1 or np.median(depth)<min(12,length*.22):continue
                        score=(quality[a]+quality[b])/2+.008*count+.1*hit[active].mean()
                        scores.append((score,[end.tolist(),p.tolist()]))
    out=[]
    for score,line in sorted(scores,reverse=True):
        if score<1.20:continue
        m=np.mean(line,axis=0)
        if any(np.linalg.norm(m-np.mean(prev,axis=0))<.37*max(math.dist(*prev),math.dist(*line))
               or math.dist(line[1],prev[1])<15*ppm for prev in out):continue
        tail,tip=np.array(line)
        axis=tail-tip
        length=np.linalg.norm(axis)
        axis/=length
        near=inkpixels[np.all(np.abs(inkpixels-tip)<8*ppm,axis=1)]-tip
        if np.sum((near@axis<-2*ppm)&(np.linalg.norm(near,axis=1)<8*ppm))>1.75*ppm**2:continue
        # Estimate the pen endpoint using a corridor that widens for long,
        # slightly curved shafts. Stop at a gap before another stroke.
        v=(inkpixels-tip)/ppm
        t=v@axis
        r=np.abs(v@np.array([-axis[1],axis[0]]))
        ok=(dist[inkpixels[:,1],inkpixels[:,0]]>9*ppm)&(t>12)&(t<min(220,length/ppm*1.36))&(r<np.minimum(14,1.75+t*.10))
        if not np.any(ok):continue
        bins=np.unique(t[ok].astype(int))
        spans=np.split(bins,np.where(np.diff(bins)>5)[0]+1)
        longest=max(spans,key=len)
        if len(longest)<17 or longest[0]>46:continue
        take=ok&(t>longest[-1]-3)&(t<longest[-1]+1)
        candidates=inkpixels[take]
        newtail=candidates[np.argmin(r[take])]
        # Prefer the end of a coherent ink stroke over an isolated speck,
        # wrinkle or neighbouring seam in the same direction.
        ids=components[inkpixels[:,1],inkpixels[:,0]]
        reach=-1
        for k in np.unique(ids[ok]):
            sel=(ids==k)&(t>4)
            if not k or sel.sum()<10:continue
            pts=v[sel]
            if np.ptp(t[sel])<16 or np.median(r[sel])>14:continue
            vx,vy,*_=cv.fitLine(pts.astype('f'),cv.DIST_L1,0,.01,.01).flatten()
            if abs(axis@[vx,vy])<.91:continue
            max_t=t[sel].max()
            if max_t<length/ppm*.5 or max_t>length/ppm*1.5 or max_t<=reach:continue
            last=sel&(t>max_t-1.6)
            cand=np.median(inkpixels[last],axis=0)
            if np.min(r[last])<max_t*.25 and dist[tuple(cand[::-1].astype(int))]>3*ppm:
                newtail=cand;reach=max_t
        if math.dist(tip,newtail)<23*ppm:continue

        out.append([newtail.tolist(),tip.tolist()])
    return out





def tick_pass(mask,dist,ppm,inner):
    cut=mask.copy()
    cut[dist<inner*ppm]=0
    n,labels,stats,_=cv.connectedComponentsWithStats(cut)
    out=[]
    for k in range(1,n):
        x,y,w,h,count=stats[k]
        if count<2*ppm**2 or max(w,h)>18*ppm:continue
        j,i=np.where(labels[y:y+h,x:x+w]==k)
        x0=i+x;y0=j+y;dep=dist[y0,x0]/ppm
        if dep.min()>inner+1.6 or not 4<=dep.max()<=17:continue
        pix=np.column_stack((x0,y0)).astype('f')
        vx,vy,cx,cy=cv.fitLine(pix,cv.DIST_L2,0,.01,.01).flatten()
        u=np.array([vx,vy]);t=pix@u
        if np.corrcoef(t,dep)[0,1]<0:u=-u;t=-t
        span=np.ptp(t)/ppm
        if span<2.4 or (np.ptp(dep)/span)<.54 or count/(span*ppm**2)>3.6:continue
        if np.std(pix@np.array([-u[1],u[0]]))>max(.78*ppm,.12*np.ptp(t)):continue
        center=np.array([cx,cy])
        base=center+u*(t.min()-center@u)
        tip=center+u*(t.max()-center@u)
        edge=base.copy()
        for j in np.arange(.4,inner+3,.4):
            p=base-u*j*ppm
            x,y=np.rint(p).astype(int)
            if x<0 or y<0 or x>=mask.shape[1] or y>=mask.shape[0] or dist[y,x]<1:break
            edge=p
        else:continue
        if any(math.dist(edge,line[0])<2*ppm for line in out):continue
        out.append([edge.tolist(),tip.tolist()])
    return out


def ticks(mask,dist,ppm):
    out=[]
    for base in (1.25,3.5,5.25):
        for line in tick_pass(mask,dist,ppm,base):
            if not any(math.dist(line[0],p[0])<3*ppm or math.dist(line[1],p[1])<2*ppm for p in out):
                out.append(line)
    return out




def suggest(img,ppm,shapes):
    for shape in shapes:
        if 'marks' in shape:continue
        item=crop(img,ppm,shape)
        if item is None:continue
        a,d,off=item
        marks=[]
        for kind,fn in [('fur',arrows),('tick',ticks)]:
            for pts in fn(a,d,ppm):
                marks.append(dict(kind=kind,points=((np.array(pts)+off)/ppm).tolist(),accepted=False,label=''))
        shape['marks']=marks

def strokes(mark):
    points=np.array(mark['points'],float)
    out=[points]
    if mark['kind']=='fur':
        a,b=points
        u=(a-b)/max(.001,np.linalg.norm(b-a))
        v=np.array([-u[1],u[0]])
        l=min(10.,.24*math.dist(a,b))
        out.extend([np.array([b,b+l*(u+k*v)]) for k in (-.46,.46)])
    return out

def same(a,b):
    """Two readings of one mark on the paper."""
    (p,q),(r,s)=a['points'],b['points']
    ends=min(max(math.dist(p,r),math.dist(q,s)),max(math.dist(p,s),math.dist(q,r)))
    return a['kind']==b['kind'] and (math.dist(p,r)<4 or math.dist(q,s)<4 or ends<8)

def for_export(shapes):
    """Every mark goes along, also the ones the app found and nobody looked at yet."""
    out=[]
    for s in shapes:
        item={k:v for k,v in s.items() if k!='checked'}
        if not item.get('marks'):item.pop('marks',None)
        out.append(item)
    return out

def valid(mark):
    pts=np.asarray(mark['points'],float)
    return (pts.shape==(2,2) and np.isfinite(pts).all() and math.dist(*pts)>=.2 and
            mark['kind'] in ('fur','tick') and isinstance(mark['accepted'],bool) and
            isinstance(mark.get('label',''),str))

def svg_marks(piece,index,quoteattr):
    from xml.sax.saxutils import escape
    out=[]
    for k,mark in enumerate(piece.get('marks',[]),1):
        typ=mark['kind']
        colour='#1564a9' if typ=='fur' else '#ad3727'
        path=' '.join(f'M {a:.5f} {b:.5f} L {c:.5f} {d:.5f}' for (a,b),(c,d) in strokes(mark))
        code=mark.get('label','')
        out.append(f'<path id="mark-{index}-{k}" data-piece="{index}" data-kind="{typ}" data-label={quoteattr(code)} stroke="{colour}" stroke-width="0.5" d="{path}"/>')
        if code:
            x,y=mark['points'][1]
            out.append(f'<text x="{x+1:.4f}" y="{y:.4f}" fill="{colour}" stroke="none" font-size="3.5">{escape(code)}</text>')
    return out

def dxf_marks(piece,bottom):
    lines=[]
    for mark in piece.get('marks',[]):
        layer='FUR_DIRECTION' if mark['kind']=='fur' else 'MATCH_MARKS'
        for (x,y),(u,v) in strokes(mark):
            lines.append(f'0\nLINE\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbLine\n10\n{x:.5f}\n20\n{bottom-y:.5f}\n11\n{u:.5f}\n21\n{bottom-v:.5f}\n')
        if mark.get('label'):
            text=mark['label'].replace('\n',' ').replace('\r',' ')
            lines.append(f'0\nTEXT\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbText\n10\n{u+1:.4f}\n20\n{bottom-v:.4f}\n40\n3.5\n1\n{text}\n100\nAcDbText\n')
    return ''.join(lines)


