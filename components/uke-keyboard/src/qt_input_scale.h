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
}
#endif
