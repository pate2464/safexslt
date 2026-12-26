"""Draw the speed chart of the README: python docs/assets/speed.py

Writes speed-light.svg and speed-dark.svg next to this file. The numbers are the ones of docs/guide/performance.md
(25 cases with real-world stylesheets, geometric mean); change both together.
"""
from pathlib import Path

ROWS = [("Windows", 0.79), ("Linux", 0.80), ("macOS*", 0.75)]
THEMES = {"light": ("#1f2328", "#59636e", "#d1d9e0", "#bc4c00"), "dark": ("#f0f6fc", "#9198a1", "#3d444d", "#f0883e")}
LEFT, FULL = 90, 480  # where the bars start, and the length of 1.0

for theme, (ink, muted, rest, ours) in THEMES.items():
    out = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 218" width="640" height="218" role="img" '
           'font-family="-apple-system,Segoe UI,Helvetica,Arial,sans-serif" font-size="13">',
           "<title>Time of sxsltproc compared with xsltproc: " + ", ".join(f"{n.rstrip('*')} {v:.2f}" for n, v in ROWS) + "</title>",
           f'<text x="0" y="16" font-size="15" font-weight="600" fill="{ink}">Time per run, xsltproc = 1.00 (shorter is faster)</text>']
    for i, (name, value) in enumerate(ROWS):
        y = 34 + i * 50
        out += [f'<text x="0" y="{y + 22}" fill="{ink}">{name}</text>',
                f'<rect x="{LEFT}" y="{y}" width="{FULL * value:.0f}" height="18" rx="3" fill="{ours}"/>',
                f'<text x="{LEFT + FULL * value + 8:.0f}" y="{y + 14}" font-weight="600" fill="{ink}">{value:.2f} sxsltproc</text>',
                f'<rect x="{LEFT}" y="{y + 22}" width="{FULL}" height="10" rx="3" fill="{rest}"/>']
    out += [f'<text x="0" y="196" font-size="12" fill="{muted}">Grey: xsltproc. Average of 25 cases with DocBook, yelp-xsl, gtk-doc and AsciiDoc stylesheets.</text>',
            f'<text x="0" y="213" font-size="12" fill="{muted}">* measured on a shared machine of GitHub, so only a rough figure</text>', "</svg>"]
    Path(__file__).with_name(f"speed-{theme}.svg").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
