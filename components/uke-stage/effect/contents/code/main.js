// SPDX-License-Identifier: MIT
"use strict";

// Minimize notifications are synchronous. The strip exposes its target for
// the duration of one change, without passing window identities over IPC.
function destination(w) {
    for (const item of effects.stackingOrder) {
        const strip = item.internalWindow;
        if (strip && strip.ukeStageFlight && item.screen === w.screen) {
            return [strip.ukeStageX, strip.ukeStageY, strip.ukeStageWidth, strip.ukeStageHeight, strip.ukeStageDuration];
        }
    }
    const icon = w.iconGeometry;
    if (icon.width && icon.height)
        return [icon.x + icon.width / 2, icon.y + icon.height / 2, icon.width, icon.height];
    return [w.x + w.width / 2, w.y + w.height, 1, 1];
}

function pair(value1, value2) { return {value1, value2}; }

function fly(w, source) {
    if (w.deleted || !w.normalWindow || w.fullScreen || effects.hasActiveFullScreenEffect ||
        !w.onCurrentDesktop || !w.onCurrentActivity || !w.width || !w.height) return;
    const target = source || destination(w);
    const [x, y, width, height, duration] = target;
    const factor = Math.min(width / w.width, height / w.height, 1);
    const out = w.minimized;
    function path(type, start, end) {
        return {type, from: out ? start : end, to: out ? end : start};
    }
    if (w.ukeFlight) {
        const direction = out === w.ukeOutbound ? Effect.Forward : Effect.Backward;
        if (!source && redirect(w.ukeFlight, direction)) return;
        cancel(w.ukeFlight);
    }
    if (w.ukeLayout) cancel(w.ukeLayout);
    w.ukeOutbound = out;
    w.ukeSource = target;
    w.ukeFlight = animate({
        window: w,
        duration: animationTime(duration || 285),
        curve: QEasingCurve.InOutCubic,
        keepAlive: false,
        animations: [
            path(Effect.Size, pair(w.width, w.height), pair(w.width * factor, w.height * factor)),
            path(Effect.Translation, pair(0, 0), pair(x - w.x - w.width / 2, y - w.y - w.height / 2)),
            {type: Effect.Opacity, from: out ? 1 : 0, to: out ? 0 : 1,
             curve: out ? QEasingCurve.InQuint : QEasingCurve.OutQuint}
        ]
    });
}
function reflow(w, old) {
    if (!old || w.move || w.resize || !w.normalWindow || w.minimized || w.deleted || w.fullScreen ||
        effects.hasActiveFullScreenEffect)
        return;
    for (const item of effects.stackingOrder) {
        const strip = item.internalWindow;
        if (!strip || item.screen !== w.screen || !strip.ukeStageLayouts ||
            !strip.ukeStageLayouts.includes("|" + [old.x, old.y, old.width, old.height].join(",") + "|")) continue;
        // Wayland may commit the arranged size just after the restore started.
        if (w.ukeFlight && !w.ukeOutbound && redirect(w.ukeFlight, Effect.Forward)) {
            fly(w, w.ukeSource);
            return;
        }
        if (w.ukeLayout) cancel(w.ukeLayout);
        w.ukeLayout = animate({
            window: w, duration: animationTime(strip.ukeStageDuration),
            curve: QEasingCurve.OutCubic, keepAlive: false,
            animations: [
                {type: Effect.Size, from: pair(old.width, old.height), to: pair(w.width, w.height)},
                {type: Effect.Translation, from: pair(old.x - w.x + (old.width - w.width) / 2,
                    old.y - w.y + (old.height - w.height) / 2), to: pair(0, 0)}
            ]
        });
        return;
    }
}
function watch(w) {
    w.minimizedChanged.connect(() => fly(w));
    if (w.normalWindow) w.windowFrameGeometryChanged.connect(reflow);
}
effects.windowAdded.connect(watch);
for (const w of effects.stackingOrder) watch(w);
