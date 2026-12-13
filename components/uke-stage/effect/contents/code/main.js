// SPDX-License-Identifier: MIT
"use strict";

// Minimize notifications are synchronous. The strip exposes its target for
// the duration of one change, without passing window identities over IPC.
function destination(w) {
    for (const item of effects.stackingOrder) {
        const strip = item.internalWindow;
        if (strip && strip.ukeStageFlight && item.screen === w.screen) {
            const width = strip.width - 32;
            return [strip.ukeStageX, strip.ukeStageY, width * 0.9, width * 0.67, strip.ukeStageDuration];
        }
    }
    const icon = w.iconGeometry;
    if (icon.width && icon.height)
        return [icon.x + icon.width / 2, icon.y + icon.height / 2, icon.width, icon.height];
    return [w.x + w.width / 2, w.y + w.height, 1, 1];
}

function fly(w) {
    if (w.deleted || !w.normalWindow || w.fullScreen || effects.hasActiveFullScreenEffect ||
        !w.onCurrentDesktop || !w.onCurrentActivity || !w.width || !w.height) return;
    const [x, y, width, height, duration] = destination(w);
    const factor = Math.min(width / w.width, height / w.height, 1);
    const out = w.minimized;
    function path(type, start, end) {
        return {type, from: out ? start : end, to: out ? end : start};
    }
    function pair(value1, value2) { return {value1, value2}; }
    if (w.ukeFlight) cancel(w.ukeFlight);
    w.ukeFlight = animate({
        window: w,
        duration: animationTime(duration || 285),
        curve: out ? QEasingCurve.InOutCubic : QEasingCurve.OutCubic,
        keepAlive: false,
        animations: [
            path(Effect.Size, pair(w.width, w.height), pair(w.width * factor, w.height * factor)),
            path(Effect.Translation, pair(0, 0), pair(x - w.x - w.width / 2, y - w.y - w.height / 2)),
            path(Effect.Opacity, 1, 0.08)
        ]
    });
}
function watch(w) {
    w.minimizedChanged.connect(() => fly(w));
}
effects.windowAdded.connect(watch);
for (const w of effects.stackingOrder) watch(w);
