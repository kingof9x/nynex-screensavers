"""Cut the pictures and numbers out of the Bonsai camo demo page.

The demo is one big HTML file with everything embedded in its JavaScript:
three PNG pictures as base64 text (ATLAS, LATLAS, PATLAS) and several lists
of numbers (GROUPS = palettes, META = shapes, LMETA/PMETA = leaf and plant
sizes, PSTALK = plant stalks, PGS = pagoda shapes).

Run this again whenever the demo changes, then rebuild:

    python3 tools/extract_demo_assets.py demo.html assets

To get demo.html, open the demo artifact and save the page (or ask Claude to
read it). Then run `node tools/capture_demo_reference.js <folder with demo.html>`
to refresh the test reference, because the tests compare against the demo.
"""
import re, json, base64, sys
src = open(sys.argv[1], encoding='utf8').read()
out = sys.argv[2]
def grab(name):
    m = re.search(r'const '+name+r'=(.*?);\n', src, re.S)
    return m.group(1)
for name, fn in [('ATLAS','atlas.png'),('LATLAS','leaves.png'),('PATLAS','plants.png')]:
    s = json.loads(grab(name))
    open(f'{out}/{fn}','wb').write(base64.b64decode(s.split(',',1)[1]))
groups = json.loads(grab('GROUPS'))
json.dump({"groups": groups}, open(f'{out}/palettes.json','w'), indent=1)
meta = json.loads(grab('META'))
lmeta = json.loads(grab('LMETA')); pmeta = json.loads(grab('PMETA')); pstalk = json.loads(grab('PSTALK'))
# PGS is JS object literal syntax: quote keys
pgs_src = grab('PGS')
pgs_src = re.sub(r'([{,])(\w+):', r'\1"\2":', pgs_src)
pgs = json.loads(pgs_src)
scene = {"print_w": meta["W"], "print_h": meta["H"],
  "sprites_note": "[class, x, y, atlasX, atlasY, w, h, centreX, centreY, edge]",
  "sprites": meta["s"], "leaves": lmeta, "plants": pmeta, "plant_stalks": pstalk,
  "pagodas": pgs}
json.dump(scene, open(f'{out}/scene.json','w'))
print(meta["W"], meta["H"], len(meta["s"]), len(pgs))
