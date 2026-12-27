"""Geometry of the KeyUp mark. Three strokes of equal width, gaps and corners; the upper arm rises above the stem: key up."""

from math import hypot, acos, tan, pi


def poly(pts, r):
    n = len(pts)
    o = []
    for i, (x, y) in enumerate(pts):
        a, b = pts[i - 1], pts[(i + 1) % n]
        u = ((a[0] - x), (a[1] - y))
        v = ((b[0] - x), (b[1] - y))
        lu, lv = hypot(*u), hypot(*v)
        u = (u[0] / lu, u[1] / lu)
        v = (v[0] / lv, v[1] / lv)
        th = acos(max(-1, min(1, u[0] * v[0] + u[1] * v[1])))
        rr = r * (0.62 if th < pi / 3 else 1)
        t = min(rr / tan(th / 2), 0.42 * lu, 0.42 * lv)
        rr = t * tan(th / 2)
        p = (x + u[0] * t, y + u[1] * t)
        q = (x + v[0] * t, y + v[1] * t)
        s = 1 if (u[0] * v[1] - u[1] * v[0]) < 0 else 0
        o.append(
            f"{'M' if i == 0 else 'L'}{p[0]:.2f} {p[1]:.2f}A{rr:.2f} {rr:.2f} 0 0 {s} {q[0]:.2f} {q[1]:.2f}"
        )
    return "".join(o) + "Z"


W = 18.4
G = 5.6
B = 85
R = 3.6  # Stroke width, gap, baseline, corner radius
# Left and right edges of the upright stroke and of the upper arm
X0 = 16
X1 = X0 + W
XA = X1 + G
XR = XA + 38
V = W * 2**0.5  # Vertical thickness of the 45-degree upper arm
TOP = 11
SUM = XR + TOP + V  # x+y of the upper arm's lower edge
STEM = poly([(X0, B - 54), (X1, B - 54), (X1, B), (X0, B)], R)
ARM = poly([(XA, SUM - XA - V), (XR, TOP), (XR, TOP + V), (XA, SUM - XA)], R)
S = SUM + G * 2**0.5
K = 11 / 17
HW = W * hypot(11, 17) / 17  # Lower leg
xl = (XA + XR) / 2 - 7
xr = xl + HW / (1 + K) * 1.0
yl = S - xl
yr = S - xr
LEG = poly([(xl, yl), (xr, yr), (xr + (B - yr) * K, B), (xl + (B - yl) * K, B)], R)


def mark(low="#fff", up="#fff", lo=1):
    o = "" if lo == 1 else f' fill-opacity="{lo}"'
    return f'<path fill="{low}"{o} d="{STEM}{LEG}"/><path fill="{up}" d="{ARM}"/>'


right = xr + (B - yr) * K
BOX = (X0, TOP, max(right, XR), B)


def icon(bg="#0b0b0d", rx=23, size=0.6, low="#fff", up="#fff", lo=1, extra=""):
    x0, y0, x1, y1 = BOX
    s = 100 * size / max(x1 - x0, y1 - y0)
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    r = f'<rect width="100" height="100" rx="{rx}" fill="{bg}"/>' if bg else ""
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{r}{extra}<g transform="translate(50 50) scale({s:.4f}) translate({-cx:.2f} {-cy:.2f})">{mark(low, up, lo)}</g></svg>'


def bare(c, lo=1, up=None):
    x0, y0, x1, y1 = BOX
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x0:.2f} {y0} {x1 - x0:.2f} {y1 - y0}">{mark(c, up or c, lo)}</svg>'
