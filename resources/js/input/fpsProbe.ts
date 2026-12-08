// Temporary measuring HUD for the TV: frame times from the first key of a burst to 1.5 s after its last key.
const hud = document.createElement('div');
hud.style.cssText = 'position:fixed;left:8px;bottom:8px;z-index:2147483647;background:#000;color:#0f0;font:18px monospace;padding:4px 8px;white-space:pre;pointer-events:none';
document.body.append(hud);
let last = 0;
let until = 0;
let seg = { start: 0, frames: 0, slow: 0, worst: 0, long: 0, longest: 0 };
let shown = '';
try {
    new PerformanceObserver((l) =>
        l.getEntries().forEach((e) => {
            if (until) (seg.long += e.duration), (seg.longest = Math.max(seg.longest, e.duration));
        }),
    ).observe({ type: 'longtask' });
} catch {
    /* no long-task timing */
}
const frame = (now: number) => {
    if (until && last) {
        const gap = now - last;
        seg.frames++;
        if (gap > 34) seg.slow++;
        seg.worst = Math.max(seg.worst, gap);
    }
    last = now;
    if (until && now > until) {
        const s = (now - seg.start) / 1000;
        shown = `${(seg.frames / s).toFixed(0)} fps ${s.toFixed(1)}s | >34ms: ${seg.slow}/${seg.frames} | worst ${seg.worst | 0}ms | long ${seg.long | 0}ms max ${seg.longest | 0}`;
        hud.textContent = shown;
        until = 0;
    }
    requestAnimationFrame(frame);
};
requestAnimationFrame(frame);
addEventListener(
    'keydown',
    () => {
        const now = performance.now();
        if (!until) seg = { start: now, frames: 0, slow: 0, worst: 0, long: 0, longest: 0 };
        until = now + 1500;
    },
    true,
);
export {};
