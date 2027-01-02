"""Lattice potentials to about 25 digits from theta products; no Ewald splitting involved.

phi_i = int_0^inf [ sum_j q_j prod_c theta(d_c, t) - q_i - Q t^(-3/2) ] t^(-1/2) dt   (cube of side 1)

The integral over (0, 0.02) is -2 q_i sqrt(0.02) up to exp(-150). Benson's series checks NaCl independently.
"""
from mpmath import mp, mpf, quad, exp, pi, sqrt, sech, cos
mp.dps = 30
T0, T1 = mpf("0.02"), mpf(90)

def theta(shift, t):
    if t >= 1:
        return sum(exp(-pi*t*(n+shift)**2) for n in range(-9, 10))
    return sum(exp(-pi*n*n/t)*cos(2*pi*n*shift) for n in range(-9, 10))/sqrt(t)

def potential(basis, i):
    q_i, r_i = basis[i]
    total = sum(q for q, _ in basis)
    def f(t):
        th = {s: theta(mpf(s)/4, t) for s in range(-3, 4)}
        s = sum(q*th[r_i[0]-r[0]]*th[r_i[1]-r[1]]*th[r_i[2]-r[2]] for q, r in basis)
        return (s - q_i - total*t**mpf(-1.5))/sqrt(t)
    knots = [T0, .03, .05, .08, .12, .2, .3, .5, .75, 1, 1.5, 2, 3, 4, 6, 8, 11, 15, 20, 30, 45, T1]
    return -2*q_i*sqrt(T0) + quad(f, knots, method="gauss-legendre") - total/T1

fcc = [(0,0,0),(0,2,2),(2,0,2),(2,2,0)]
wrap = lambda r: tuple(x % 4 for x in r)
nacl = [(1,r) for r in fcc] + [(-1,wrap((r[0]+2,r[1],r[2]))) for r in fcc]
cscl = [(1,(0,0,0)),(-1,(2,2,2))]
zns  = [(1,r) for r in fcc] + [(-1,(r[0]+1,r[1]+1,r[2]+1)) for r in fcc]
caf2 = [(2,r) for r in fcc] + [(-1,wrap((r[0]+s,r[1]+s,r[2]+s))) for r in fcc for s in (1,3)]
benson = 12*pi*sum(sech(pi/2*sqrt(mpf(m*m+n*n)))**2 for m in range(1,50,2) for n in range(1,50,2))
show = lambda name, v: print(f"{name:<34}{mp.nstr(v, 22)}", flush=True)
show("NaCl M(nn), Benson sech^2", benson)
show("NaCl M(nn), theta", -potential(nacl,0)/2)
show("CsCl M(nn)", -potential(cscl,0)*sqrt(mpf(3))/2)
show("ZnS  M(nn)", -potential(zns,0)*sqrt(mpf(3))/4)
show("CaF2 energy per formula * a", potential(caf2,0) - potential(caf2,4))
show("sc  one-component v*a", potential([(1,(0,0,0))],0))
show("bcc one-component v*a", potential([(1,(0,0,0)),(1,(2,2,2))],0))
show("fcc one-component v*a", potential([(1,r) for r in fcc],0))
