// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_INPUT_SCALE_H
#define UKE_KEYBOARD_QT_INPUT_SCALE_H
#include <QtGui/QScreen>
#include <QtGui/QWindow>
#include <qpa/qplatformscreen.h>
#include <qpa/qplatformwindow.h>

namespace uke {
constexpr qreal keyInputScale(qreal deviceRatio, qreal bufferRatio) {
    return bufferRatio > 0 ? deviceRatio / bufferRatio : deviceRatio;
}

// QPA positions include Qt's coordinate scaling but exclude buffer scaling.
// A render-control window has no platform window. Its DPR comes from the
// associated screen, which can be the external display after DSI withdrawal.
inline qreal keyInputScale(const QWindow &window) {
    if (const auto *platform = window.handle())
        return keyInputScale(window.devicePixelRatio(), platform->devicePixelRatio());
    const auto *screen = window.screen();
    if (screen && screen->handle())
        return keyInputScale(screen->devicePixelRatio(), screen->handle()->devicePixelRatio());
    return window.devicePixelRatio();
}

// Qt selects the virtual sibling containing each global touch point when
// mapping native coordinates to logical ones. Invert that choice for the
// relay, including render-control windows spanning two differently scaled
// outputs. In a gap Qt falls back to the window's own screen.
inline QPointF keyNativePosition(const QWindow &window, QPointF global, qreal scale) {
    auto *screen = window.screen();
    if (!screen)
        return global * scale;
    if (!screen->geometry().contains(global.toPoint())) {
        if (auto *other = screen->virtualSiblingAt(global.toPoint()); other && other->handle()) {
            screen = other;
            scale = keyInputScale(screen->devicePixelRatio(), screen->handle()->devicePixelRatio());
        }
    }
    const QPointF origin = screen->geometry().topLeft();
    return origin + (global - origin) * scale;
}
}
#endif
