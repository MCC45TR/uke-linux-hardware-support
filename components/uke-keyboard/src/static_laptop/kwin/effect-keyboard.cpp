// SPDX-License-Identifier: GPL-2.0-or-later
#include <core/session.h>
#include <effect/effecthandler.h>
#include <effect/quickeffect.h>
#include <input.h>
#include <input_event.h>
#include <inputmethod.h>
#include <inputpanelv1window.h>
#include <main.h>
#include <plugin.h>
#include <wayland/seat.h>
#include <wayland/surface.h>
#include <workspace.h>
#include <QDBusConnection>
#include <QDBusMessage>
#include <wayland_server.h>

#include <KConfigGroup>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QPointer>
#include <QQmlComponent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QTimer>
#include <cmath>

#ifndef UKE_EFFECT_KEYBOARD_QML
#define UKE_EFFECT_KEYBOARD_QML "/usr/share/uke-plasma-keyboard-rs/EffectKeyboardSurface.qml"
#endif

namespace {
class EffectKeyboard final : public KWin::Plugin, public KWin::InputEventFilter
{
    Q_OBJECT

public:
    EffectKeyboard()
        : KWin::InputEventFilter(KWin::InputFilterOrder::ScreenEdge)
        , component(KWin::effects->qmlEngine(), QUrl::fromLocalFile(QStringLiteral(UKE_EFFECT_KEYBOARD_QML)))
    {
        KWin::input()->installInputEventFilter(this);
        connect(KWin::effects, &KWin::EffectsHandler::activeFullScreenEffectChanged, this, &EffectKeyboard::schedule);
        connect(KWin::effects, &KWin::EffectsHandler::screenAboutToLock, this, [this] {
            keyboardTouches.clear();
            clear();
        });
        connect(KWin::effects, &KWin::EffectsHandler::screenLockingChanged, this, &EffectKeyboard::schedule);
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::cursorRectangleChanged, this, [this] {
            if (KWin::waylandServer()->isScreenLocked()) {
                schedule();
            }
        });
        connect(qGuiApp, &QGuiApplication::focusObjectChanged, this, &EffectKeyboard::schedule);
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::panelChanged, this, [this] {
            publishedSize = {};
            lockSpace = {};
            schedule();
        });
        auto *workspace = KWin::Workspace::self();
        connect(workspace, &KWin::Workspace::outputsChanged, this, &EffectKeyboard::schedule);
        connect(workspace, &KWin::Workspace::activeOutputChanged, this, &EffectKeyboard::schedule);
        connect(workspace, &KWin::Workspace::windowAdded, this, &EffectKeyboard::watchDock);
        connect(workspace, &KWin::Workspace::windowRemoved, this, [this](KWin::Window *window) {
            if (window->isDock()) {
                schedule();
            }
        });
        for (auto *window : workspace->windows()) {
            watchDock(window);
        }
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::visibleChanged, this, &EffectKeyboard::schedule);
        connect(KWin::kwinApp()->session(), &KWin::Session::activeChanged, this, &EffectKeyboard::schedule);
        schedule();
    }

    ~EffectKeyboard() override
    {
        if (KWin::input()) {
            KWin::input()->uninstallInputEventFilter(this);
        }
        clear();
    }

    // Touching the virtual pad is not an outside click on the pointer's
    // popup. Only forward contacts hitting KWin's own input-method client,
    // after the lock filter and before desktop drag and popup handling.
    bool touchDown(KWin::TouchDownEvent *event) override
    {
        auto *server = KWin::waylandServer();
        if (!server || server->isScreenLocked() || !server->inputMethodConnection()
            || KWin::effects->activeFullScreenEffect() || !KWin::kwinApp()->session()->isActive()) {
            return false;
        }
        auto *window = KWin::input()->findToplevel(event->pos);
        if (!window || !window->surface() || window->surface()->client() != server->inputMethodConnection()
            || !selectedProvider()) {
            return false;
        }
        auto *seat = server->seat();
        seat->setTimestamp(event->time);
        auto *point = seat->notifyTouchDown(window->surface(), window->bufferGeometry().topLeft(), event->id, event->pos);
        if (!point) {
            return false;
        }
        keyboardTouches.insert(event->id);
        return true;
    }

    bool touchMotion(KWin::TouchMotionEvent *event) override
    {
        if (!keyboardTouches.contains(event->id)) {
            return false;
        }
        auto *seat = KWin::waylandServer()->seat();
        seat->setTimestamp(event->time);
        seat->notifyTouchMotion(event->id, event->pos);
        return true;
    }

    bool touchUp(KWin::TouchUpEvent *event) override
    {
        if (!keyboardTouches.remove(event->id)) {
            return false;
        }
        auto *seat = KWin::waylandServer()->seat();
        seat->setTimestamp(event->time);
        seat->notifyTouchUp(event->id);
        return true;
    }

    bool touchCancel() override
    {
        keyboardTouches.clear();
        return false;
    }

    Q_INVOKABLE void press(int id, qreal x, qreal y)
    {
        if (!targetValid() || points.contains(id) || points.size() >= 8 || !inside(x, y)) {
            return;
        }
        auto *seat = KWin::waylandServer()->seat();
        const auto buffer = panel->bufferGeometry();
        if (seat->notifyTouchDown(panel->surface(), QPointF(buffer.x(), buffer.y()), wireId(id), globalPosition(x, y))) {
            points.insert(id);
            seat->notifyTouchFrame();
        }
    }

    Q_INVOKABLE void move(int id, qreal x, qreal y)
    {
        if (!targetValid() || !points.contains(id) || !std::isfinite(x) || !std::isfinite(y)) {
            return;
        }
        auto *seat = KWin::waylandServer()->seat();
        seat->notifyTouchMotion(wireId(id), globalPosition(x, y));
        seat->notifyTouchFrame();
    }

    Q_INVOKABLE void release(int id)
    {
        if (!targetValid()) {
            cancel();
            return;
        }
        if (!points.remove(id)) {
            return;
        }
        auto *seat = KWin::waylandServer()->seat();
        seat->notifyTouchUp(wireId(id));
        seat->notifyTouchFrame();
    }

    Q_INVOKABLE void cancel()
    {
        if (points.isEmpty()) {
            return;
        }
        if (auto *server = KWin::waylandServer()) {
            auto *seat = server->seat();
            seat->notifyTouchCancel();
        }
        points.clear();
    }

private:
    static int wireId(int id) { return 0x40000000 | (id & 0x0fffffff); }

    bool inside(qreal x, qreal y) const
    {
        return x >= 0 && x < item->width() && y >= 0 && y < item->height();
    }

    QPointF globalPosition(qreal x, qreal y) const
    {
        const auto frame = panel->frameGeometry();
        return QPointF(frame.x() + x, frame.y() + y);
    }

    bool targetValid() const
    {
        return item && panel && panel->surface() && KWin::waylandServer() && !KWin::waylandServer()->isScreenLocked()
            && !KWin::waylandServer()->seat()->focusedKeyboardSurface()
            && KWin::kwinApp()->session()->isActive() && KWin::kwinApp()->inputMethod()->isVisible()
            && KWin::kwinApp()->inputMethod()->panel() == panel
            && KWin::effects->activeFullScreenEffect() == scene && effectEditorFocused(item->window());
    }

    static bool selectedProvider()
    {
        const KConfigGroup wayland(KWin::kwinApp()->config(), QStringLiteral("Wayland"));
        return wayland.readEntry("InputMethod", QString())
            == QStringLiteral("/usr/share/applications/org.uke.PlasmaKeyboardRust.desktop");
    }

    static bool effectEditorFocused(const QQuickWindow *window)
    {
        auto *editor = qobject_cast<QQuickItem *>(QGuiApplication::focusObject());
        if (!editor || editor->window() != window) {
            return false;
        }
        QInputMethodQueryEvent query(Qt::ImEnabled);
        QCoreApplication::sendEvent(editor, &query);
        return query.value(Qt::ImEnabled).toBool();
    }

    void focusEffectEditor(KWin::QuickSceneEffect *effect, QQuickWindow *window)
    {
        auto *seat = KWin::waylandServer()->seat();
        if (!seat->focusedKeyboardSurface() || !effectEditorFocused(window)) {
            return;
        }
        auto *method = KWin::kwinApp()->inputMethod();
        const bool requested = method->isVisible();
        // Match the effect's hardware-keyboard routing before accepting touches.
        seat->setFocusedKeyboardSurface(nullptr);
        if (requested) {
            QTimer::singleShot(55, this, [effect = QPointer(effect), window = QPointer(window)] {
                auto *method = KWin::kwinApp()->inputMethod();
                if (effect && window && selectedProvider() && KWin::effects->activeFullScreenEffect() == effect
                    && !KWin::waylandServer()->isScreenLocked() && KWin::kwinApp()->session()->isActive()
                    && method->isActive() && !method->isVisible() && effectEditorFocused(window)) {
                    method->forceActivate();
                }
            });
        }
    }

    void watchDock(KWin::Window *window)
    {
        if (window->isDock()) {
            connect(window, &KWin::Window::frameGeometryChanged, this, &EffectKeyboard::schedule);
            schedule();
        }
    }

    void alignLockPanel(KWin::InputPanelV1Window *dock)
    {
        auto *method = KWin::kwinApp()->inputMethod();
        auto *server = KWin::waylandServer();
        auto *workspace = KWin::Workspace::self();
        auto *output = workspace->activeOutput();
        if (!output || !dock->surface() || dock->surface()->client() != server->inputMethodConnection()
            || !method->isActive() || !KWin::kwinApp()->session()->isActive()) {
            return;
        }
        const auto screen = workspace->clientArea(KWin::FullScreenArea, output);
        const auto frame = dock->frameGeometry();
        // The panel may have been mapped before KWin switched from the
        // desktop's work area to the locker. Ignore desktop struts here.
        if (method->isVisible() && frame.height() > 0 && frame.height() <= screen.height()
            && screen.contains(frame.center()) && screen.bottom() - frame.bottom() >= 1) {
            dock->move(QPointF(frame.x(), screen.bottom() - frame.height()));
        }
        const auto cursor = method->cursorRectangle();
        if (cursor.height() <= 0 || !screen.contains(cursor.center())) {
            return;
        }
        // Only transmit available vertical space. No cursor X, editor
        // contents, or authentication state crosses the session bus.
        const int room = std::floor(screen.bottom() - cursor.bottom() - std::max(18.0, double(cursor.height())));
        const QSize space(std::round(screen.height()), room);
        if (room < 72 || space == lockSpace) {
            return;
        }
        auto message = QDBusMessage::createMethodCall(QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("/org/uke/PlasmaKeyboardRust"), QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("LockClearance"));
        message.setAutoStartService(false);
        message << space.width() << space.height();
        if (QDBusConnection::sessionBus().send(message)) {
            lockSpace = space;
        }
    }

    void publishArea(bool fullscreen)
    {
        auto *workspace = KWin::Workspace::self();
        auto *output = workspace->activeOutput();
        if (!output) {
            return;
        }
        const auto area = workspace->clientArea(fullscreen ? KWin::FullScreenArea : KWin::MaximizeArea, output);
        const QSize size(std::floor(area.width()), std::floor(area.height()));
        if (size == publishedSize || size.isEmpty()) {
            return;
        }
        auto message = QDBusMessage::createMethodCall(QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("/org/uke/PlasmaKeyboardRust"), QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("WorkArea"));
        message.setAutoStartService(false);
        message << size.width() << size.height();
        if (QDBusConnection::sessionBus().send(message)) {
            publishedSize = size;
        }
    }

    void schedule()
    {
        retries = 30;
        queueRefresh(0);
    }

    void queueRefresh(int delay)
    {
        if (queued) {
            return;
        }
        queued = true;
        QTimer::singleShot(delay, this, [this] {
            queued = false;
            refresh();
        });
    }

    void clear()
    {
        cancel();
        if (item) {
            item->setVisible(false);
            item->deleteLater();
        }
        disconnect(blurWatch);
        disconnect(frameWatch);
        disconnect(closeWatch);
        item = nullptr;
        panel = nullptr;
        scene = nullptr;
    }

    void refresh()
    {
        auto *method = KWin::kwinApp()->inputMethod();
        auto *nextPanel = method->panel();
        auto *nextScene = qobject_cast<KWin::QuickSceneEffect *>(KWin::effects->activeFullScreenEffect());
        if (nextPanel && selectedProvider()) {
            if (KWin::waylandServer()->isScreenLocked()) {
                alignLockPanel(nextPanel);
            } else {
                lockSpace = {};
                publishArea(nextScene != nullptr);
            }
        }
        if (!nextScene || KWin::waylandServer()->isScreenLocked()
            || !KWin::kwinApp()->session()->isActive()
            || !selectedProvider()) {
            clear();
            return;
        }
        const QByteArrayView effectName(nextScene->metaObject()->className());
        if (!effectName.endsWith("OverviewEffect") && !effectName.endsWith("WindowViewEffect")) {
            clear();
            return;
        }
        auto *view = nextScene->activeView();
        if (!view && nextPanel) {
            view = nextScene->viewForScreen(nextPanel->output());
        }
        if (!view || !view->rootItem() || !component.isReady()) {
            if (component.isError()) {
                return;
            }
            if (retries-- > 0) {
                queueRefresh(16);
            }
            return;
        }
        focusEffectEditor(nextScene, view->window());
        if (!nextPanel || !method->isVisible() || !effectEditorFocused(view->window())) {
            clear();
            return;
        }
        auto *container = view->contentItem();
        if (!item || nextPanel != panel || nextScene != scene || item->parentItem() != container) {
            clear();
            panel = nextPanel;
            scene = nextScene;
            auto *created = component.createWithInitialProperties({
                {QStringLiteral("bridge"), QVariant::fromValue(static_cast<QObject *>(this))},
                {QStringLiteral("sceneRoot"), QVariant::fromValue(view->rootItem())},
                {QStringLiteral("windowId"), QVariant::fromValue(panel->internalId())},
            });
            item = qobject_cast<QQuickItem *>(created);
            if (!item) {
                delete created;
                return;
            }
            item->setParent(container);
            item->setParentItem(container);
            item->setZ(10000);
            if (panel->surface()) {
                blurWatch = connect(panel->surface(), &KWin::SurfaceInterface::blurChanged, this, &EffectKeyboard::schedule);
            }
            frameWatch = connect(panel, &KWin::Window::frameGeometryChanged, this, &EffectKeyboard::schedule);
            closeWatch = connect(panel, &KWin::Window::closed, this, &EffectKeyboard::clear);
        }
        const auto frame = panel->frameGeometry();
        const auto output = view->geometry();
        item->setSize(QSizeF(frame.width(), frame.height()));
        // The scene covers the panel struts. Keep touch forwarding in the real
        // input surface's coordinates while presenting against the scene edge.
        item->setPosition(QPointF((output.width() - frame.width()) / 2, output.height() - frame.height()));
        item->setProperty("blurEnabled", panel->surface() && !panel->surface()->blurRegion().isEmpty());
    }

    QQmlComponent component;
    QPointer<QQuickItem> item;
    QPointer<KWin::InputPanelV1Window> panel;
    QPointer<KWin::QuickSceneEffect> scene;
    QSize publishedSize;
    QSize lockSpace;
    QMetaObject::Connection blurWatch;
    QMetaObject::Connection frameWatch;
    QMetaObject::Connection closeWatch;
    QSet<int> keyboardTouches;
    QSet<int> points;
    int retries = 0;
    bool queued = false;
};

class EffectKeyboardFactory final : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID PluginFactory_iid FILE "effect-keyboard.json")
    Q_INTERFACES(KWin::PluginFactory)

public:
    std::unique_ptr<KWin::Plugin> create() const override
    {
        if (!KWin::effects || !KWin::waylandServer() || !KWin::kwinApp()->inputMethod() || !KWin::kwinApp()->session()) {
            return {};
        }
        return std::make_unique<EffectKeyboard>();
    }
};
}

#include "effect-keyboard.moc"
