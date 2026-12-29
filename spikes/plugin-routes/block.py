import sys,time,numpy as np
from math import sin,cos
def rhs(x,u):
    s,c=sin(x[2]),cos(x[2]);d=1+0.1*s*s
    a=(u+0.1*s*(0.5*x[3]*x[3]-9.81*c))/d
    return (x[1],a,x[3],(9.81*s-a*c)/0.5)
def small(x,u,dt):
    add=lambda k,h:[a+h*b for a,b in zip(x,k)]
    a=rhs(x,u);b=rhs(add(a,dt/2),u);c=rhs(add(b,dt/2),u);d=rhs(add(c,dt),u)
    return [v+dt/6*(p+2*q+2*r+s) for v,p,q,r,s in zip(x,a,b,c,d)]
def grid(x):
    y=x.copy();y[1:-1,1:-1]+=0.1*(x[:-2,1:-1]+x[2:,1:-1]+x[1:-1,:-2]+x[1:-1,2:]-4*x[1:-1,1:-1]);return y
if len(sys.argv)>1:
    n=int(sys.argv[1]);i,o=sys.stdin.buffer,sys.stdout.buffer;size=8*(n*n or 6)
    while (b:=i.read(size)) and len(b)==size:
        if n: o.write(grid(np.frombuffer(b).reshape(n,n)).tobytes())
        else:
            v=np.frombuffer(b).tolist();o.write(np.array(small(v[:4],v[4],v[5])+v[4:]).tobytes())
        o.flush()
else:
    def best(f,k):
        r=[]
        for _ in range(7):
            t=time.perf_counter()
            for _ in range(k): f()
            r.append((time.perf_counter()-t)/k)
        return min(r)*1e6
    st=np.array([0,0,.1,0.]) # as a block would see it: a numpy view in, written back
    def one(): st[:]=small(st.tolist(),0.1,1e-6)
    print(f"python in process      small {best(one,5000):9.3f} us")
    for n in (128,512):
        x=np.random.rand(n,n)
        def g(): x[:]=grid(x)
        print(f"numpy in process    grid {n} {best(g,60):9.1f} us")
