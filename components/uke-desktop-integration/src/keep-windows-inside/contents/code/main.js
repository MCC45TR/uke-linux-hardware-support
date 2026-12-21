// SPDX-License-Identifier: GPL-2.0-or-later
// KWin leaves normal windows where they were when the screen is rotated, so
// they end up partly outside. Fit them into the work area after a change of
// the screen geometry, and restore the earlier place when it changes back.
const DELAY = 150; // ms; lets panels and maximised windows settle first
const SETTLE = 1200; // ms; windows resize asynchronously on Wayland
const places = new Map(); // window id -> screen key -> work-area offsets
let pending = false;

function managed(w) {
    return w && !w.deleted && (w.normalWindow || w.dialog) && w.moveable
        && !w.move && !w.resize && !w.fullScreen && w.maximizeMode === 0 && !w.tile;
}
function area(w) { return workspace.clientArea(KWin.MaximizeArea, w); }
function key(w) {
    const a = area(w);
    return (w.output ? w.output.name : "") + ":" + Math.round(a.width) + "x" + Math.round(a.height);
}
function remember(w) {
    if (pending || !managed(w))
        return;
    const id = String(w.internalId), g = w.frameGeometry, a = area(w);
    if (a.width <= 0 || a.height <= 0) return;
    if (!places.has(id))
        places.set(id, new Map());
    const history = places.get(id);
    const screen = key(w);
    history.delete(screen);
    history.set(screen, { x: g.x - a.x, y: g.y - a.y, width: g.width, height: g.height });
    if (history.size > 16) history.delete(history.keys().next().value);
}
function fit(w) {
    if (!managed(w))
        return;
    const a = area(w), g = w.frameGeometry;
    if (a.width <= 0 || a.height <= 0) return;
    const history = places.get(String(w.internalId));
    const saved = history && history.get(key(w));
    let { x, y, width, height } = saved || g;
    if (saved) { x += a.x; y += a.y; }
    if (w.resizeable) {
        width = Math.min(width, Math.max(a.width, w.minSize.width));
        height = Math.min(height, Math.max(a.height, w.minSize.height));
    } else {
        width = g.width;
        height = g.height;
    }
    // Top left wins when the window cannot be made small enough.
    x = Math.max(a.x, Math.min(x, a.x + a.width - width));
    y = Math.max(a.y, Math.min(y, a.y + a.height - height));
    if (x !== g.x || y !== g.y || width !== g.width || height !== g.height)
        w.frameGeometry = { x: x, y: y, width: width, height: height };
}
function all(f) { for (const w of workspace.windowList()) f(w); }

const settled = new QTimer();
settled.singleShot = true;
settled.interval = SETTLE;
settled.timeout.connect(() => {
    pending = false;
    all(remember);
});

const timer = new QTimer();
timer.singleShot = true;
timer.interval = DELAY;
timer.timeout.connect(() => {
    all(fit);
    settled.start();
});
function changed() {
    pending = true;
    settled.stop();
    timer.start();
}
function watch(w) {
    w.interactiveMoveResizeFinished.connect(() => remember(w));
    remember(w);
}

all(watch);
workspace.windowAdded.connect(watch);
workspace.windowRemoved.connect(w => places.delete(String(w.internalId)));
workspace.virtualScreenGeometryChanged.connect(changed);
workspace.screensChanged.connect(changed);
changed(); // also fits windows that are outside when the script starts
