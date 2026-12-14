// SPDX-License-Identifier: MIT
"use strict";

// Shared with the native Stage model. The minimizedChanged signal can precede
// mapping the strip, so the moving window carries its own destination.
const stageFlightRole = 0x554b45;
const stagePlacementRole = 0x554b46;

// KWin delivers minimizedChanged inside the controller's park() call. Take
// the live source rectangle before the card can be reused for the next row.
function destination(w) {
    const stage = w.data(stageFlightRole);
    if (stage && stage.length >= 6) {
        const duration = stage[4];
        w.setData(stageFlightRole, duration);
        return {x: stage[0], y: stage[1], width: stage[2], height: stage[3], duration, curve: stage[5], overlay: stage[6] === true};
    }
    let durationMs = animationTime(285);
    let curve = QEasingCurve.InOutSine;
    for (const item of effects.stackingOrder) {
        const rail = item.internalWindow;
        if (!rail || typeof rail.ukeStageDuration !== "number" || item.screen !== w.screen) continue;
        durationMs = rail.ukeStageDuration;
        curve = rail.ukeStageEasing ?? curve;
        if (rail.ukeStageFlight) {
            const duration = rail.ukeStageDuration;
            rail.ukeStageMillis = duration;
            rail.flightAccepted = true;
            return {x: rail.ukeStageX, y: rail.ukeStageY, width: rail.ukeStageWidth,
                    height: rail.ukeStageHeight, duration, curve};
        }
    }
    // External activation, for example via the task manager, can unpark
    // a client before the controller sees the change.
    const duration = durationMs;
    if (!w.minimized && w.ukeParkedAt) {
        w.ukeParkedAt.duration = duration;
        w.ukeParkedAt.curve = curve;
        return w.ukeParkedAt;
    }
    const icon = w.iconGeometry;
    if (icon.width && icon.height)
        return {x: icon.x + icon.width / 2, y: icon.y + icon.height / 2, width: icon.width, height: icon.height, duration, curve, icon: true};
    return {x: w.x + w.width / 2, y: w.y + w.height, width: 1, height: 1, duration, curve, icon: true};
}

function pair(value1, value2) { return {value1, value2}; }

function frame(r) {
    return {x: r.x + r.width / 2, y: r.y + r.height / 2, width: r.width, height: r.height};
}

function travel(w, from, to, ms, out, curve) {
    const live = w.ukeTravel;
    // Position and Size are absolute. A Wayland configure acknowledgement
    // may change the underlying frame while these two tracks are running.
    // Retarget from KWin's own interpolated values instead of replaying
    // either the old frame or the thumbnail.
    const absolute = from.x >= 0 && from.y >= 0 && to.x >= 0 && to.y >= 0;
    const size = pair(to.width, to.height);
    const center = pair(to.x, to.y);
    if (live) {
        const previous = live.to;
        if (absolute && live.absolute && Date.now() < live.end) {
            const remaining = live.out === out ? Math.max(60, live.end - Date.now()) : ms;
            if (previous.x === to.x && previous.y === to.y && previous.width === to.width &&
                previous.height === to.height && live.out === out) return;
            if (retarget(live.ids[0], size, remaining) && retarget(live.ids[1], center, remaining)) {
                if (live.out !== out && live.ids.length > 2)
                    retarget(live.ids[2], out ? 0 : 1, remaining);
                live.to = to;
                live.end = Date.now() + remaining;
                live.out = out;
                return;
            }
        }
        cancel(live.ids);
    }

    // Effect.Position treats negative coordinates as an unused axis.
    const x = absolute ? 0 : w.x + w.width / 2;
    const y = absolute ? 0 : w.y + w.height / 2;
    const tracks = [
        {type: Effect.Size, from: pair(from.width, from.height), to: size},
        {type: absolute ? Effect.Position : Effect.Translation,
         from: pair(from.x - x, from.y - y), to: pair(to.x - x, to.y - y)}
    ];
    // A real Stage target supplies the underlying live image. Only fade
    // while minimizing to the desktop's ordinary task-manager icon.
    if (from.icon || to.icon) {
        tracks.push({type: Effect.Opacity, from: out ? 1 : 0, to: out ? 0 : 1});
    }
    const ids = animate({window: w, duration: ms, curve, keepAlive: false, animations: tracks});
    w.ukeTravel = {ids, absolute, to, end: Date.now() + ms, out, curve};
}

function clearTravel(w) {
    if (w.ukeTravel) cancel(w.ukeTravel.ids);
    w.ukeTravel = null;
    w.ukeParkedAt = null;
}

function placeInMode(w) {
    return w.data(stagePlacementRole) > 0;
}

effects.windowDataChanged.connect((w, role) => {
    // Activating or pausing the whole mode is a layout change. Discard a
    // previous flight before showing the window at its actual desktop frame.
    if (role === stagePlacementRole && placeInMode(w)) clearTravel(w);
});

function fly(w) {
    if (placeInMode(w) || w.deleted || !w.normalWindow || w.fullScreen || effects.hasActiveFullScreenEffect ||
        !w.onCurrentDesktop || !w.onCurrentActivity || !w.width || !w.height) return;
    const out = w.minimized;
    const card = destination(w);
    if (card.duration <= 0) {
        clearTravel(w);
        return;
    }
    if (card.overlay) {
        if (w.ukeTravel) cancel(w.ukeTravel.ids);
        // The QML surface draws the same client as a projected quad. Keep
        // the compositor's ordinary desktop image below it until handoff.
        const ids = animate({window: w, duration: Math.max(1, card.duration - 12), keepAlive: false,
            animations: [{type: Effect.Opacity, from: 0, to: 0}]});
        w.ukeTravel = {ids, overlay: true, end: Date.now() + card.duration};
        w.ukeParkedAt = out ? Object.assign({}, card, {overlay: false}) : null;
        return;
    }
    const desktop = frame(w);
    const factor = Math.min(card.width / w.width, card.height / w.height, 1);
    const small = {x: card.x, y: card.y, width: w.width * factor, height: w.height * factor, icon: card.icon};
    w.ukeParkedAt = out && !card.icon ? card : null;
    travel(w, out ? desktop : small, out ? small : desktop,
           card.duration, out, card.curve);
}

function reflow(w, old) {
    if (placeInMode(w) || !old || w.move || w.resize || !w.normalWindow || w.minimized || w.deleted || w.fullScreen ||
        effects.hasActiveFullScreenEffect || !w.width || !w.height) return;
    const live = w.ukeTravel;
    if (live?.overlay && Date.now() < live.end) return;
    if (live && !live.out && Date.now() < live.end) {
        travel(w, frame(old), frame(w), Math.max(60, live.end - Date.now()), false, live.curve);
        return;
    }
    for (const item of effects.stackingOrder) {
        const rail = item.internalWindow;
        if (!rail || item.screen !== w.screen || !rail.ukeStageLayouts ||
            !rail.ukeStageLayouts.includes("|" + [old.x, old.y, old.width, old.height].join(",") + "|")) continue;
        if (rail.ukeStageDuration <= 0) return;
        travel(w, frame(old), frame(w), rail.ukeStageDuration, false,
               rail.ukeStageEasing ?? QEasingCurve.OutCubic);
        return;
    }
}
function watch(w) {
    if (!w.normalWindow) return;
    w.minimizedChanged.connect(() => fly(w));
    w.windowFrameGeometryChanged.connect(reflow);
    w.windowStartUserMovedResized.connect(() => {
        if (w.ukeTravel) cancel(w.ukeTravel.ids);
        w.ukeTravel = null;
    });
}
effects.windowAdded.connect(watch);
for (const w of effects.stackingOrder) watch(w);
