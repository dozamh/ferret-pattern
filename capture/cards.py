"""Local geometric recognition of flat rectangular references. No OCR or external services."""
import cv2 as cv
import numpy as np
from itertools import combinations

WIDTH, HEIGHT = 85.60, 53.98

def coarse_quads(photo):
    scale=min(1.,2100/max(photo.shape[:2]))
    im=cv.resize(photo,None,fx=scale,fy=scale,interpolation=cv.INTER_AREA)
    h,w=im.shape[:2]
    sm=cv.GaussianBlur(im,(5,5),1)
    lab=cv.cvtColor(sm,cv.COLOR_BGR2Lab)
    masks=[cv.Canny(sm,28,65), cv.Canny(lab,16,40)]
    # Segment background by chroma and contrast in several colour channels.
    for ch in (*cv.split(lab),cv.cvtColor(sm,cv.COLOR_BGR2HSV)[:,:,1]):
        _,m=cv.threshold(ch,0,255,cv.THRESH_BINARY+cv.THRESH_OTSU)
        masks.append(m)
    seen=[]
    for idx,mask in enumerate(masks):
        k=cv.getStructuringElement(cv.MORPH_ELLIPSE,(5,5))
        mask=cv.morphologyEx(mask,cv.MORPH_CLOSE,k)
        for contour in cv.findContours(mask,cv.RETR_LIST,cv.CHAIN_APPROX_SIMPLE)[0]:
            area=cv.contourArea(contour)
            if not max(360,h*w*.00025)<area<h*w*.17:continue
            hull=cv.convexHull(contour)
            if area<cv.contourArea(hull)*.86:continue
            per=cv.arcLength(hull,True)
            for tol in (.017,.028,.042):
                p=cv.approxPolyDP(hull,tol*per,True)[:,0].astype(float)
                if len(p)<=4: break
            if len(p)!=4 or not cv.isContourConvex(np.float32(p)):continue
            x,y=p.T
            if min(x.min(),y.min(),w-x.max(),h-y.max())<=2:continue
            d=np.roll(p,-1,axis=0)-p
            lengths=np.linalg.norm(d,axis=1)
            averages=(lengths[:2]+lengths[2:])/2
            ratio=max(averages)/min(averages)
            if not 1.12<ratio<2.35 or min(lengths)<14:continue
            u=d/lengths[:,None]
            if abs((u*np.roll(u,1,axis=0)).sum(axis=1)).max()>.54:continue
            if abs(np.sum(u[:2]*u[2:],axis=1)).min()<.95:continue
            if np.argmax(averages)==1:p=np.roll(p,1,axis=0)
            center=p.mean(axis=0)
            if any(np.linalg.norm(center-c)<min(lengths)*.24 for c in seen):continue
            seen.append(center)
            yield (p+.5)/scale-.5

def refine(img,quad):
    """Fit the four actual straight sides instead of the rounded corners."""
    lengths=np.linalg.norm(quad-np.roll(quad,1,axis=0),axis=1)
    r=int(np.clip(.155*lengths.min(),4,26))
    lines=[];quality=[]
    for a,b in zip(quad,np.roll(quad,-1,axis=0)):
        t=np.linspace(.115,.885,60)
        pos=a+(b-a)*t[:,None]
        u=(b-a)/np.linalg.norm(b-a)
        normal=np.array([-u[1],u[0]])
        offsets=np.arange(-r-2,r+3,dtype=float)
        grid=pos[:,None,:]+offsets[None,:,None]*normal
        pixels=cv.remap(img,grid.astype('f'),None,cv.INTER_LINEAR,borderMode=cv.BORDER_REPLICATE).astype('f')
        mag=np.linalg.norm(pixels[:,3:-1]-pixels[:,1:-3],axis=2)
        # Vote along straight candidate lines. This rejects logos and highlights and
        # avoids jumping to an internal stripe halfway along an edge.
        sigma=max(1.,min(2.5,r*.10))
        score=cv.GaussianBlur(mag,(0,0),sigma)
        ticks=np.arange(-r,r+1)
        slopes=np.linspace(-r,r,2*r+1)
        paths=np.rint(ticks[None,:,None]+slopes[:,None,None]*(t-.5)).astype(int)+r
        valid=(paths>=0)&(paths<=2*r)
        rows=np.arange(len(pos))
        values=score[rows,paths.clip(0,2*r)]*valid
        votes=np.minimum(values,45).mean(axis=2)*(1-.32*ticks/r)
        line=paths[np.unravel_index(votes.argmax(),votes.shape)]
        idx=np.clip(line[:,None]+np.arange(-2,3),0,2*r)
        peak=idx[rows,score[rows[:,None],idx].argmax(axis=1)]
        strong=score[rows,peak]>12
        if strong.mean()<.68:return None
        j=np.clip(peak,1,score.shape[1]-2)
        l,m,rr=[score[rows,j+k] for k in (-1,0,1)]
        dis=peak-r+np.clip(.5*(l-rr)/np.minimum(-.01,l-2*m+rr),-.5,.5)
        xy=pos+dis[:,None]*normal
        inside=strong.copy()
        for tol in (max(2.5,r*.34),max(1.5,r*.16),max(1.3,r*.12)):
            vx,vy,x,y=cv.fitLine(xy[inside].astype('f'),cv.DIST_HUBER,0,.01,.01).flatten().astype(float)
            ln=np.array([-vy,vx,vy*x-vx*y])
            inside=(np.abs(xy@ln[:2]+ln[2])<tol)&strong
            if inside.mean()<.52:return None
        quality.append(inside.mean())
        lines.append(ln)
    cross=np.cross(np.roll(lines,1,axis=0),lines)
    if np.any(abs(cross[:,2])<.6):return None
    p=cross[:,:2]/cross[:,2,None]
    if np.linalg.norm(p-quad,axis=1).max()>r*2.8:return None
    if cv.contourArea(np.float32(p),oriented=True)<0:p=p[[1,0,3,2]]
    return p,float(np.mean(quality))

def candidates(img):
    refined=[]
    for p in coarse_quads(img):
        result=refine(img,p)
        if result is not None:refined.append(result)
    return sorted(refined,key=lambda v:-v[1])


def measurements(points,H):
    p=cv.perspectiveTransform(np.float64(points).reshape(1,-1,2),H).reshape(-1,4,2)
    lengths=np.linalg.norm(p[:,[0,1,2,3,0,1]]-p[:,[1,2,3,0,2,3]],axis=2)
    d=np.hypot(WIDTH,HEIGHT)
    return lengths-[WIDTH,HEIGHT,WIDTH,HEIGHT,d,d]

def agreeing(points,H):
    err=measurements(points,H)
    return np.flatnonzero((np.abs(err).max(axis=1)<2.9)&(np.mean(err**2,axis=1)<1.45**2))

def discover(img,fit):
    """Seed with distributed pairs, extend by consensus, then refit all inliers."""
    options=candidates(img)
    if len(options)<2:return [],'Need two clear cards, well separated.'
    quads=np.array([p for p,_ in options])
    centers=quads.mean(axis=1)
    areas=np.array([cv.contourArea(np.float32(p)) for p in quads])
    h,w=img.shape[:2]
    full=np.array([[0,0],[w,0],[w,h],[0,h]])
    seeds=[]
    for i,j in combinations(range(len(quads)),2):
        dist=np.linalg.norm(centers[i]-centers[j])/max(w,h)
        if dist<.18 or abs(np.log(areas[i]/areas[j]))>1.16:continue
        seeds.append((dist+options[i][1]+options[j][1],i,j))
    choices={}
    for _,i,j in sorted(seeds,reverse=True)[:120]:
        try:
            H,res=fit(quads[[i,j]].reshape(-1,2),WIDTH,HEIGHT,(w,h))
            den=full@H[2,:2]+H[2,2]
            if den.min()<.42*den.max():continue
            ids=tuple(agreeing(quads,H))
            if i not in ids or j not in ids or ids in choices:continue
            group=quads[list(ids)].reshape(-1,2)
            H,res=fit(group,WIDTH,HEIGHT,(w,h))
            if len(agreeing(group,H))!=len(ids):continue
            score=np.sqrt(np.mean(res**2))+1.-np.mean([options[k][1] for k in ids])
            choices[ids]=score
        except (ValueError,np.linalg.LinAlgError):continue
    if not choices:return [],'No reliable group of standard cards. Try manual points.'
    ranked=sorted(choices,key=lambda ids:(-len(ids),choices[ids]))
    ids=ranked[0]
    if any(len(other)==len(ids) and choices[other]<choices[ids]+.4 and
           len(set(ids)&set(other))<2 for other in ranked[1:]):
        return [],'Multiple possible card groups. Mark the cards manually.'
    return quads[list(ids)].reshape(-1,2).tolist(),f'{len(ids)} standard cards'

