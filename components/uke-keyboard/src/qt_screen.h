// SPDX-License-Identifier: MIT
#ifndef UKE_KEYBOARD_QT_SCREEN_H
#define UKE_KEYBOARD_QT_SCREEN_H

#include <QtGui/QGuiApplication>
#include <QtGui/QScreen>
#include <QtGui/QWindow>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickWindow>

namespace uke
{
inline void releaseHiddenResources(QWindow *window)
{
    auto *quick = qobject_cast<QQuickWindow *>(window);
    if (!quick || quick->property("surfaceInUse").toBool()) {
        return;
    }
    if (auto *engine = qmlEngine(quick)) {
        engine->collectGarbage();
        engine->trimComponentCache();
    }
    quick->releaseResources();
}

inline QScreen *borrowedWindowScreen(const QWindow *window)
{
    auto *screen = window ? window->screen() : nullptr;
    if (screen) {
        // QWindow and the Wayland integration retain this application-owned screen.
        QQmlEngine::setObjectOwnership(screen, QQmlEngine::CppOwnership);
    }
    return screen;
}

inline QScreen *assignNamedScreen(QWindow *window, const QString &name)
{
    if (!window || name.isEmpty()) {
        return nullptr;
    }
    for (auto *screen : QGuiApplication::screens()) {
        if (screen->name() == name) {
            window->setScreen(screen);
            return window->screen() == screen ? borrowedWindowScreen(window) : nullptr;
        }
    }
    return nullptr;
}
}

#endif
