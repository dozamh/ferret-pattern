"""Image geometry and export, independent of the desktop UI. Coordinates in mm, Y down."""
import json
from pathlib import Path
from xml.sax.saxutils import quoteattr
import cv2 as cv
import numpy as np
import cards
import ink

DICT = cv.aruco.getPredefinedDictionary(cv.aruco.DICT_4X4_50)
MODES = ['Ferret markers', 'Frame · 4 corners', 'Reference beside pieces', 'Overhead · 2 points', 'Cards · 2 or more']
METHODS = ['Background contrast', 'Light on dark', 'Dark on light', 'Neutral pieces on colour']

def load_photo(file):
    """The picture, and the file's own bytes to keep (packed anew only when it is made smaller)."""
    raw = np.fromfile(file, np.uint8)
    img = cv.imdecode(raw, cv.IMREAD_COLOR) if raw.size else None
    if img is None:
        raise ValueError('Cannot read photo. Try JPEG or PNG. Convert HEIC photos before loading.')
    small = max(img.shape[:2]) <= 6000
    if not small:
        img = cv.resize(img, None, fx=6000/max(img.shape[:2]), fy=6000/max(img.shape[:2]), interpolation=cv.INTER_AREA)
    keep = small and Path(file).suffix.lower() in ('.jpg', '.jpeg', '.png', '.webp') and raw.size < 1.5e7
    return img, raw.tobytes() if keep else pack(img)

def read_photo(file):
    return load_photo(file)[0]

def pack(img):
    ok, data = cv.imencode('.jpg', img, [cv.IMWRITE_JPEG_QUALITY, 95])
    if not ok: raise ValueError('Could not store this photo.')
    return data.tobytes()

def markers(img,detail=False):
    gray = cv.cvtColor(img, cv.COLOR_BGR2GRAY)
    detector = cv.aruco.ArucoDetector(DICT)
    found = {}; outline={}; duplicate=False
    for size in (2100, 6000):
        s = min(1, size / max(gray.shape))
        a = gray if s == 1 else cv.resize(gray, None, fx=s, fy=s, interpolation=cv.INTER_AREA)
        quads, ids, _ = detector.detectMarkers(a)
        if ids is not None:
            for quad, key in zip(quads,ids.ravel()):
                if key<=3 and np.count_nonzero(ids==key)>1:duplicate=True
                if key > 3: continue
                p = quad[0].copy()/s
                cv.cornerSubPix(gray,p,(4,4),(-1,-1),(cv.TERM_CRITERIA_EPS|cv.TERM_CRITERIA_MAX_ITER,20,0.02))
                a0,b,c,d = np.column_stack([p,np.ones(4)])
                center = np.cross(np.cross(a0,c),np.cross(b,d))
                if abs(center[2]) > 1e-6:
                    outline[int(key)]=p.copy()
                    found[int(key)] = (center[:2]/center[2]).tolist()
        if len(found)==4 or s==1: break
    return (found,outline,duplicate) if detail else found

def transform(pts,H):
    return cv.perspectiveTransform(np.float64(pts)[None],H)[0]


def fit_cards(points,w,h,image_size):
    """Fit a metric homography from two or more independently rotated rectangles.
    The unknown plane transform has 5 free parameters after fixing origin + rotation.
    Minimize all 4 edges and both diagonals per reference in mm.
    """
    pts=np.array(points,float)
    if len(pts)<8 or len(pts)%4 or any(not cv.isContourConvex(np.float32(p)) or cv.contourArea(np.float32(p),oriented=True)<150 for p in pts.reshape(-1,4,2)):
        raise ValueError('Click each card clockwise, starting along its long edge. Use 4 corners per card.')
    mid=np.array(image_size)/2
    norm=max(image_size)
    n=len(pts)//4
    centers=pts.reshape(-1,4,2).mean(axis=1)
    if np.max(np.linalg.norm(centers[:,None]-centers,axis=2))<norm*.18:
        raise ValueError('Place the cards farther apart in opposite areas of the frame.')
    A=np.array([[1,0,-mid[0]],[0,1,-mid[1]],[0,0,norm]])
    diag=np.hypot(w,h)
    target=np.array([w,h,w,h,diag,diag]*n)
    def matrix(v):
        a,b,c,p,r=v
        return np.array([[a,0,0],[b,c,0],[p,r,1.]])@A
    def error(v):
        u=transform(pts,matrix(v)).reshape(n,4,2)
        delta=u[:,[0,1,2,3,0,1]]-u[:,[1,2,3,0,2,3]]
        return np.linalg.norm(delta,axis=2).ravel()-target
    guess=w*norm/np.linalg.norm(pts[1]-pts[0])
    v=np.array([guess,0,guess,0,0])
    for i in range(24):
        err=error(v)
        J=np.column_stack([(error(v+dv)-err)/1.e-6 for dv in np.eye(5)*1.e-6])
        change=np.linalg.lstsq(J,err,rcond=None)[0]
        v-=change
        if np.linalg.norm(change)<1.e-7:break
    residual=error(v)
    if not np.isfinite(residual).all() or max(abs(residual))>min(w,h)*.08 or min(v[0],v[2])<=0:
        raise ValueError('Card measurements disagree. Zoom in and click the projected square corners. Start each with its long edge.')
    return matrix(v)/norm,residual


def auto_reference(img):
    """Use a verified default board first. Never guess custom marker spacing."""
    found,outline,duplicate=markers(img,True)
    message=''
    if len(found)==4 and not duplicate:
        points=[found[k] for k in (0,1,3,2)]
        src=np.float32(points)
        if cv.isContourConvex(src) and cv.contourArea(src,oriented=True)>200:
            H=cv.getPerspectiveTransform(src,np.float32([[0,0],[800,0],[800,600],[0,600]]))
            squares=transform(np.vstack(list(outline.values())),H).reshape(-1,4,2)
            edges=np.linalg.norm(squares-np.roll(squares,1,axis=1),axis=2)
            if np.max(np.abs(edges-60))<5 and abs(edges.mean()-60)<2.:
                return found,dict(mode=0,width=800,height=600,points=points),'Ferret markers · 800 × 600 mm'
        message='Marker spacing differs from the default. Verify width and height.'
    elif duplicate:message='Duplicate marker IDs. Check the marker layout.'
    elif found:message=f'{len(found)} of 4 markers. '
    points,note=cards.discover(img,fit_cards)
    if points:
        return found,dict(mode=4,width=cards.WIDTH,height=cards.HEIGHT,points=points),note
    return found,None,(message if len(found)==4 or duplicate else message+note)

def plane(shape,cal):
    """From a photo of this shape to mm: (matrix, width, height)."""
    mode,w,h=cal['mode'],cal['width'],cal['height']
    pts=np.float32(cal['points'])
    ih,iw=shape[:2]
    rect=np.float32([[0,0],[w,0],[w,h],[0,h]])
    full=np.float64([[0,0],[iw,0],[iw,ih],[0,ih]])
    if mode==4:
        H,res=fit_cards(pts,w,h,(iw,ih))
    elif mode==3:
        if len(pts)!=2 or np.linalg.norm(pts[1]-pts[0])<10: raise ValueError('Choose two well-separated points on a known length.')
        scale=w/np.linalg.norm(pts[1]-pts[0])
        H=np.diag([scale,scale,1.])
    else:
        if len(pts)!=4 or not cv.isContourConvex(pts) or cv.contourArea(pts,oriented=True)<200:
            raise ValueError('Select four corners clockwise from top left. The rectangle must have visible area.')
        H=cv.getPerspectiveTransform(pts,rect)
    if mode>=2:
        denom=full@H[2,:2]+H[2,2]
        if min(denom)*max(denom)<=0 or np.min(abs(denom))<.06*np.max(abs(denom)):
            raise ValueError('Perspective is too steep. Try a more overhead shot or frame just the working area.')
        projected=transform(full,H)
        origin=projected.min(axis=0)
        w,h=np.ptp(projected,axis=0)
        H[:2]-=np.outer(origin,H[2])
    if not (np.isfinite([w,h]).all() and 1<min(w,h) and max(w,h)<50000):
        raise ValueError('Check your reference dimensions and corner order.')
    return H,w,h

def rectify(img,cal):
    mode=cal['mode']
    pts=np.float32(cal['points'])
    ih,iw=img.shape[:2]
    H,w,h=plane(img.shape,cal)
    rect=np.float32([[0,0],[w,0],[w,h],[0,h]])
    ppm=min(4.,3600/max(w,h))
    matrix=np.diag([ppm,ppm,1.])@H
    size=round(w*ppm),round(h*ppm)
    if min(size)<20: raise ValueError('The reference is too narrow. Check the dimensions.')
    warp=cv.warpPerspective(img,matrix,size,flags=cv.INTER_LINEAR,borderMode=cv.BORDER_REPLICATE)
    valid=np.full(warp.shape[:2],255,np.uint8)
    if mode==0:
        for x,y in rect:
            r=round(47*ppm)
            x,y=round(x*ppm),round(y*ppm)
            cv.rectangle(valid,(x-r,y-r),(x+r,y+r),0,-1)
    if mode in (2,4):
        valid=cv.warpPerspective(np.full((ih,iw),255,np.uint8),matrix,size,flags=cv.INTER_NEAREST)
        for poly in transform(pts,matrix).reshape(-1,4,2):
            cv.fillConvexPoly(valid,np.rint(poly).astype('int32'),0)
        valid=cv.erode(valid,np.ones((7,7),np.uint8))
        warp[valid==0]=(35,32,30)
    return warp,ppm,valid

def detect(img,ppm,valid,method,threshold,min_area,epsilon,sample=None):
    # Lightly blur sensor noise. Use the most common background tone or a picked swatch.
    img=cv.GaussianBlur(img,(5,5),0)
    if method==0:
        lab=cv.cvtColor(img,cv.COLOR_BGR2LAB)
        if sample is not None:
            x,y=np.int32(np.array(sample)*ppm)
            swatch=lab[max(0,y-5):y+6,max(0,x-5):x+6]
            if not swatch.size: raise ValueError('Pick a background point inside the image.')
            color=np.median(swatch.reshape(-1,3),axis=0)
        else:
            pixels=lab[::7,::7][valid[::7,::7]>0]
            if len(pixels)==0: raise ValueError('No usable background. Check the reference size.')
            q=(pixels.astype(np.int32)//16)@np.array([256,16,1])
            color=np.median(pixels[q==np.argmax(np.bincount(q))],axis=0)
        L,a,b=cv.split(cv.absdiff(lab,tuple(float(x) for x in color)))
        diff=cv.addWeighted(L,0.72,cv.add(a,b),1.4,0)
        mask=cv.threshold(diff,threshold,255,cv.THRESH_BINARY)[1]
    elif method==3:
        sat=cv.cvtColor(img,cv.COLOR_BGR2HSV)[:,:,1]
        mask=cv.threshold(sat,threshold,255,cv.THRESH_BINARY_INV)[1]
    else:
        gray=cv.cvtColor(img,cv.COLOR_BGR2GRAY)
        mask=cv.threshold(gray,threshold,255,cv.THRESH_BINARY if method==1 else cv.THRESH_BINARY_INV)[1]
    mask[valid==0]=0
    r=max(1,round(.4*ppm))
    k=cv.getStructuringElement(cv.MORPH_ELLIPSE,(2*r+1,)*2)
    mask=cv.morphologyEx(mask,cv.MORPH_OPEN,k)
    mask=cv.morphologyEx(mask,cv.MORPH_CLOSE,k)
    edge=cv.erode(valid,np.ones((5,5),np.uint8),borderValue=0)
    shapes=[]; clipped=0
    for cnt in cv.findContours(mask,cv.RETR_EXTERNAL,cv.CHAIN_APPROX_SIMPLE)[0]:
        if cv.contourArea(cnt)<100*min_area*ppm**2: continue
        if np.any(edge[cnt[:,0,1],cnt[:,0,0]]==0):
            clipped+=1
            continue
        poly=cv.approxPolyDP(cnt,epsilon*ppm,True)[:,0].astype(float)/ppm
        if len(poly)>=3:
            shapes.append(poly.tolist())
    shapes.sort(key=lambda p: min(y for x,y in p))
    return [dict(name=f'Piece {i+1:02d}',points=pts) for i,pts in enumerate(shapes)],clipped

def simple(points):
    # Check segments of a closed polygon for non-adjacent intersections.
    a=np.asarray(points,float)
    n=len(a)
    if n<3 or not np.isfinite(a).all() or abs(cv.contourArea(np.float32(a)))<0.01: return False
    b=np.roll(a,-1,axis=0)
    if np.min(np.linalg.norm(b-a,axis=1))<.001: return False
    lo,hi=np.minimum(a,b),np.maximum(a,b)
    def cross(u,v): return u[...,0]*v[...,1]-u[...,1]*v[...,0]
    for i in range(n-2):
        j=np.arange(i+2,n if i else n-1)
        j=j[np.all((lo[j]<=hi[i]) & (hi[j]>=lo[i]),axis=1)]
        if not len(j): continue
        d=b[i]-a[i]; e=b[j]-a[j]
        side1=cross(d,a[j]-a[i])*cross(d,b[j]-a[i])
        side2=cross(e,a[i]-a[j])*cross(e,b[i]-a[j])
        if ((side1<=0)&(side2<=0)).any(): return False
    return True

def export_data(shapes,kind):
    if not shapes: raise ValueError('Add an outline first.')
    shapes=ink.for_export(shapes)
    for item in shapes:
        if not simple(item['points']):
            raise ValueError(item['name']+' has a crossed or collapsed outline. Adjust its points before exporting.')
    geometry=[s['points'] for s in shapes]
    for s in shapes:
        for m in s.get('marks',[]):
            if not ink.valid(m):raise ValueError('Check marks on '+s['name'])
            geometry.extend(ink.strokes(m))
            if m.get('label'):
                tx,ty=m['points'][1]
                geometry.append([[tx+2+3.5*len(m['label']),ty-4]])
    p=np.vstack(geometry)
    x,y=p.min(axis=0)-2
    w,h=np.ptp(p,axis=0)+4
    if kind=='json':
        return json.dumps(dict(format='ferret-capture-1',units='mm',axis='x-right y-down',
                               closed=True, outlines=shapes),indent=2,ensure_ascii=False,allow_nan=False)
    if kind=='svg':
        lines=[f'<svg xmlns="http://www.w3.org/2000/svg" width="{w:.5f}mm" height="{h:.5f}mm" viewBox="{x:.5f} {y:.5f} {w:.5f} {h:.5f}">',
               '<g fill="none" stroke="black" stroke-width="0.2" stroke-linejoin="round">']
        group=None
        for i,s in enumerate(shapes):
            if s.get('photo')!=group:
                if group is not None:lines.append('</g>')
                group=s['photo']
                lines.append(f'<g id="photo-{group}" data-source={quoteattr(s["source"])}>')
            path=' L '.join(f'{a:.5f} {b:.5f}' for a,b in s['points'])
            lines.append(f'<path id="piece-{i+1}" data-name={quoteattr(s["name"])} d="M {path} Z"/>')
            lines.extend(ink.svg_marks(s,i+1,quoteattr))
        if group is not None:lines.append('</g>')
        return '\n'.join(lines+['</g>','</svg>'])
    if kind!='dxf': raise ValueError('Select SVG, DXF or JSON.')
    out='0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n'
    for s in shapes:
        layer=f"PHOTO_{s['photo']:02d}" if 'photo' in s else '0'
        out+=f'0\nLWPOLYLINE\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbPolyline\n90\n{len(s["points"])}\n70\n1\n'
        for a,b in s['points']: out+=f'10\n{a:.5f}\n20\n{y+h-b:.5f}\n'
        out+=ink.dxf_marks(s,y+h)
    return out+'0\nENDSEC\n0\nEOF\n'


def demo():
    """Synthetic fixture at 3px/mm with an exact 100 mm span and known test polygons."""
    scale=3
    rng=np.random.default_rng(4)
    img=np.empty((2100,2700,3),np.uint8)
    img[:]=(64,58,54)
    def xy(x,y): return (round((x+50)*scale),round((y+50)*scale))
    for k,(x,y) in enumerate([(0,0),(800,0),(0,600),(800,600)]):
        cv.rectangle(img,xy(x-43,y-43),xy(x+43,y+43),(250,250,250),-1)
        i,j=xy(x-30,y-30)
        img[j:j+180,i:i+180]=cv.aruco.generateImageMarker(DICT,k,180)[:,:,None]
    def pattern(p,label,pos,color):
        pts=np.int32([xy(*v) for v in p])
        cv.fillPoly(img,[pts],color,cv.LINE_AA)
        x,y=pos
        cv.putText(img,label,xy(x,y),cv.FONT_HERSHEY_SIMPLEX,2,(66,65,62),5,cv.LINE_AA)
        cv.arrowedLine(img,xy(x+5,y+28),xy(x+60,y+28),(65,60,62),6,cv.LINE_AA,tipLength=.25)
    pattern([(70,100),(150,65),(235,70),(301,110),(337,155),(357,225),(290,290),(255,216),(258,303),(160,311),(94,258),(68,179)],
            'A1',(168,158),(176,221,235))
    pattern([(430,100),(650,100),(650,220),(430,220)],'B2',(511,152),(189,212,226))
    pattern([(90,390),(230,350),(358,383),(325,447),(285,479),(202,505),(135,504),(90,470)],
            'A2',(183,421),(196,219,225))
    pattern([(428,360),(522,290),(587,284),(658,313),(727,390),(685,500),(586,520),(574,432),(551,521),(448,475)],
            'C1',(540,368),(198,221,236))
    cv.line(img,xy(140,550),xy(240,550),(235,235,235),3)
    for x in [140,240]: cv.line(img,xy(x,545),xy(x,555),(235,235,235),3)
    cv.putText(img,'100 mm',xy(253,555),0,1.1,(230,230,230),2,cv.LINE_AA)
    H=cv.getPerspectiveTransform(np.float32([[0,0],[2700,0],[2700,2100],[0,2100]]),
                                np.float32([[360,55],[2580,220],[2780,2090],[50,1970]]))
    img=cv.warpPerspective(img,H,(2860,2160),borderValue=(45,39,38))
    img=cv.GaussianBlur(img,(5,5),1.2)
    return cv.add(img,rng.normal(0,2,img.shape).astype('int16'),dtype=cv.CV_8U)
if __name__=='__main__':
    img=demo()
    mp=markers(img)
    print(mp)
    cal=dict(mode=0,width=800,height=600,points=[mp[k] for k in [0,1,3,2]])
    a,s,v=rectify(img,cal)
    shapes,n=detect(a,s,v,0,42,4,1)
    for item in shapes: print(item['name'],np.ptp(item['points'],axis=0),simple(item['points']))

