import sys, time
from Xlib import X, display, protocol
d = display.Display(':0')
wid = int(sys.argv[1]); win = d.create_resource_object('window', wid)
root = d.screen().root
def ev(cls, x, y, detail=0, state=0):
    e = cls(time=X.CurrentTime, root=root, window=win, same_screen=1, child=X.NONE,
            root_x=x, root_y=y, event_x=x, event_y=y, state=state, detail=detail)
    win.send_event(e, propagate=False); d.flush()
# args: wid then ops: m:x:y  c:x:y:button  s:sec
for op in sys.argv[2:]:
    p = op.split(':')
    if p[0]=='m': ev(protocol.event.MotionNotify, int(p[1]), int(p[2]))
    elif p[0]=='c':
        x,y,b=int(p[1]),int(p[2]),int(p[3])
        ev(protocol.event.MotionNotify, x, y); time.sleep(0.05)
        ev(protocol.event.ButtonPress, x, y, detail=b); time.sleep(0.05)
        ev(protocol.event.ButtonRelease, x, y, detail=b, state=(X.Button1Mask<<(b-1)) if b<=5 else 0)
    elif p[0]=='s': time.sleep(float(p[1]))
    time.sleep(0.1)
