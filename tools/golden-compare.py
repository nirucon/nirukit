#!/usr/bin/env python3
"""Compare two folders of golden PNGs. Every image in REF must exist in NEW
with the same size; a pixel differs when any channel moves more than TOL
(anti-aliasing noise), and at most MAX_FRAC of the pixels may differ.

    golden-compare.py REF NEW [--tol 24] [--max-frac 0.0005] [--diff DIR]
"""
import argparse, os, sys
from PIL import Image, ImageChops

ap = argparse.ArgumentParser()
ap.add_argument('ref'); ap.add_argument('new')
ap.add_argument('--tol', type=int, default=24)
ap.add_argument('--max-frac', type=float, default=0.0005)
ap.add_argument('--diff')
a = ap.parse_args()
bad = 0
names = sorted(f for f in os.listdir(a.ref) if f.endswith('.png'))
if not names:
    sys.exit('no PNG files in ' + a.ref)
for n in names:
    p = os.path.join(a.new, n)
    if not os.path.exists(p):
        print(f'MISSING {n}'); bad += 1; continue
    r = Image.open(os.path.join(a.ref, n)).convert('RGB')
    w = Image.open(p).convert('RGB')
    if r.size != w.size:
        print(f'SIZE    {n}: {r.size} -> {w.size}'); bad += 1; continue
    d = ImageChops.difference(r, w)
    if d.getbbox() is None:
        print(f'same    {n}'); continue
    m = d.convert('L').point(lambda v: 255 if v > a.tol else 0)
    off = m.histogram()[255]
    frac = off / (r.size[0] * r.size[1])
    ok = frac <= a.max_frac
    print(f'{"aa" if ok else "DIFF":7} {n}: {off} px ({frac:.4%}) over tol, box {d.getbbox()}')
    if not ok:
        bad += 1
        if a.diff:
            os.makedirs(a.diff, exist_ok=True)
            out = r.copy(); out.paste((255, 0, 255), mask=m); out.save(os.path.join(a.diff, n))
sys.exit(1 if bad else 0)
