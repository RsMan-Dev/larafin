"""Draw the README benchmark charts from docs/results/bench.json as light and dark SVG files."""
import html
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RESULTS = ROOT / "docs" / "results"
W, PAD, LABEL_W, BAR_H, GAP, GROUP_GAP = 860, 16, 190, 12, 2, 14
X0 = PAD + LABEL_W  # bar area start
X1 = W - 70  # bar area end
COLORS = ["#aa5cc3", "#e8833a", "#2f81f7", "#79b8ff", "#1a7f37", "#56d364"]
FONT = "-apple-system, Segoe UI, Helvetica, Arial, sans-serif"
THEMES = {
    "": {"bg": "#ffffff", "text": "#1f2328", "grid": "#d0d7de"},
    "-dark": {"bg": "#0d1117", "text": "#e6edf3", "grid": "#30363d"},
}


def fmt(v):
    """Integers get a thousands separator, other numbers keep their given form."""
    return f"{int(v):,}" if float(v).is_integer() else str(v)


def nice_step(raw):
    mag = 10 ** math.floor(math.log10(raw))
    return next(m * mag for m in (1, 2, 5, 10) if m * mag >= raw)


def scale(values, log):
    """Return (lo, hi, tick values) of the bar scale; linear has 5 intervals."""
    if log:
        a = math.floor(math.log10(min(values)))
        b = max(math.ceil(math.log10(max(values))), a + 1)
        return 10.0 ** a, 10.0 ** b, [10.0 ** p for p in range(a, b + 1)]
    step = nice_step(max(values) / 5)
    return 0.0, 5 * step, [k * step for k in range(6)]


def frac(v, lo, hi, log):
    """Position of v on the bar scale: 0 at lo, 1 at hi."""
    if log:
        return (math.log10(v) - math.log10(lo)) / (math.log10(hi) - math.log10(lo))
    return (v - lo) / (hi - lo)


def tick_label(v, log):
    if not log:
        return fmt(v)
    p = round(math.log10(v))
    if p < 3:
        return f"{10 ** p}"
    if p < 6:
        return f"{10 ** (p - 3)}k"
    return f"{10 ** (p - 6)}M"


def text(x, y, s, fill, anchor="start", size=12, weight="normal"):
    return (f'<text x="{x:g}" y="{y:g}" font-size="{size}" font-weight="{weight}" '
            f'text-anchor="{anchor}" fill="{fill}">{html.escape(s)}</text>')


def legend(servers, t):
    out, x, y = [], PAD, 46
    for i, name in enumerate(servers):
        w = 14 + len(name) * 6.8 + 16
        if x > PAD and x + w > W - PAD:
            x, y = PAD, y + 18
        out.append(f'<rect x="{x:g}" y="{y}" width="10" height="10" rx="2" fill="{COLORS[i]}"/>')
        out.append(text(x + 14, y + 9, name, t["text"]))
        x += w
    return out, y + 10


def chart(c, servers, t):
    rows = list(c["rows"].items())
    values = [v for _, row in rows for v in row]
    lo, hi, ticks = scale(values, c["log"])
    group_h = len(servers) * BAR_H + (len(servers) - 1) * GAP
    legend_svg, top = legend(servers, t)
    top += 18
    bottom = top + len(rows) * group_h + (len(rows) - 1) * GROUP_GAP
    out = [text(PAD, 28, c["title"], t["text"], size=15, weight="bold")] + legend_svg
    for tv in ticks:
        x = X0 + frac(tv, lo, hi, c["log"]) * (X1 - X0)
        out.append(f'<line x1="{x:.1f}" y1="{top - 6}" x2="{x:.1f}" y2="{bottom + 4}" stroke="{t["grid"]}"/>')
        out.append(text(x, bottom + 18, tick_label(tv, c["log"]), t["text"], anchor="middle"))
    for g, (label, row) in enumerate(rows):
        gy = top + g * (group_h + GROUP_GAP)
        out.append(text(X0 - 10, gy + group_h / 2 + 4, label, t["text"], anchor="end"))
        for i, v in enumerate(row):
            y = gy + i * (BAR_H + GAP)
            end = X0 + frac(v, lo, hi, c["log"]) * (X1 - X0)
            out.append(f'<rect x="{X0}" y="{y}" width="{end - X0:.1f}" height="{BAR_H}" fill="{COLORS[i]}"/>')
            out.append(text(end + 5, y + 10, fmt(v), t["text"]))
    height = bottom + 30
    head = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {height}" width="{W}" '
            f'height="{height}" role="img" font-family="{FONT}">'
            f'<title>{html.escape(c["title"])}</title>'
            f'<rect width="{W}" height="{height}" rx="6" fill="{t["bg"]}"/>')
    return "\n".join([head, *out, "</svg>", ""])


def self_check():
    lo, hi, _ = scale([45, 24140], True)
    assert frac(lo, lo, hi, True) == 0 and frac(hi, lo, hi, True) == 1
    assert fmt(498800) == "498,800" and fmt(18.5) == "18.5"


def main():
    self_check()
    data = json.loads((RESULTS / "bench.json").read_text(encoding="utf-8"))
    for c in data["charts"]:
        for suffix, t in THEMES.items():
            path = RESULTS / f"{c['file']}{suffix}.svg"
            path.write_text(chart(c, c.get("servers", data["servers"]), t), encoding="utf-8")
            print(f"wrote {path.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
