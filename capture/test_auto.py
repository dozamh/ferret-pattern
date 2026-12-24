"""Generate oblique views of one to six unmarked ID-1 rectangles."""
import cv2 as cv
import numpy as np
import engine as e
from cards import candidates, WIDTH, HEIGHT

def scene(n=4,add_decoy=False):
    img=np.full((1360,1980,3),(60,80,100),np.uint8)
    positions=[(240,230,17),(1630,1100,77),(250,1120,29),(1630,180,-12),
               (940,110,-2),(920,1200,91)]
    for i,(x,y,angle) in enumerate(positions[:n]):
        corners=cv.boxPoints(((x,y),(WIDTH*3,HEIGHT*3),angle))
        cv.fillConvexPoly(img,np.int32(corners),[(140,55,30),(210,225,245),(30,170,200)][i%3],cv.LINE_AA)
        cv.circle(img,(x-10,y-10),22,(10,40,20),-1)
    if add_decoy:cv.rectangle(img,(690,730),(1040,960),(201,180,232),-1)
    cv.fillPoly(img,[np.int32([[850,325],[1320,480],[1350,830],[1110,650],[880,625]])],(235,235,235))
    H=cv.getPerspectiveTransform(np.float32([[0,0],[1980,0],[1980,1360],[0,1360]]),
            np.float32([[190,30],[1880,90],[1990,1420],[8,1300]]))
    a=cv.warpPerspective(img,H,(2000,1450),borderValue=(43,46,50))
    return cv.GaussianBlur(a,(5,5),1.2),H
def test_cards():
    for n in (0,1,2,3,4,5,6):
        photo,proj=scene(n,True)
        found,cal,note=e.auto_reference(photo)
        print(n,note)
        if n<2:
            assert cal is None
            continue
        assert cal and cal['mode']==4 and len(cal['points'])==n*4
        H,err=e.fit_cards(cal['points'],WIDTH,HEIGHT,(2000,1450))
        a,b=e.transform([[360,640],[1560,640]],H@proj)
        error=abs(np.linalg.norm(a-b)-400.)
        print('400 mm span, absolute error',round(error,2))
        assert error<4
        warp,s,mask=e.rectify(photo,cal)
        assert len(cv.findContours(255-mask,cv.RETR_EXTERNAL,cv.CHAIN_APPROX_SIMPLE)[0])>=n
    demo=e.demo()
    _,c,_=e.auto_reference(demo)
    assert c['mode']==0
    partial=demo.copy()
    partial[:400,:800]=80
    _,c,_=e.auto_reference(partial)
    assert c is None
    compressed=cv.resize(demo,None,fx=.4,fy=.4,interpolation=cv.INTER_AREA)
    assert e.auto_reference(compressed)[1]['mode']==0
    print('PASS: complete board, partial board, card count, outlier and independent span')
if __name__=='__main__':test_cards()

