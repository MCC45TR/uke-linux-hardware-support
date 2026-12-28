// SPDX-License-Identifier: GPL-2.0-or-later
#include <core/session.h>
#include <effect/effecthandler.h>
#include <effect/quickeffect.h>
#include <input.h>
#include <input_event_spy.h>
#include <touch_input.h>
#include "shortcut-contacts.h"
#include <input_event.h>
#include <inputmethod.h>
#include <inputpanelv1window.h>
#include <main.h>
#include <plugin.h>
#include <wayland/seat.h>
#include <wayland/surface.h>
#include <wayland/textinput_v2.h>
#include <QStyleHints>
#include <QSignalBlocker>
#include <scene/windowitem.h>
#include <workspace.h>
#include <QDBusConnection>
#include <QDBusMessage>
#include <wayland_server.h>

#include <KConfigGroup>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QPointer>
#include <QQmlComponent>
#include <QQmlContext>
#include <QLineF>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QTimer>
#include <cmath>
#include <memory>

#ifndef UKE_EFFECT_KEYBOARD_QML
#define UKE_EFFECT_KEYBOARD_QML "/usr/share/uke-plasma-keyboard-rs/EffectKeyboardSurface.qml"
#endif

namespace {
// The lock and final forward filters can consume a down with no eligible
// surface. Only stop a tail immediately before either would notify an
// empty seat. Earlier gesture, input method and screen-edge owners keep
// their full stream. Never guess the owner of an individual finger.
class EmptySeatGuard final : public KWin::InputEventFilter
{
public:
    explicit EmptySeatGuard(KWin::InputFilterOrder::Order stage)
        : InputEventFilter(stage)
        , lockBoundary(stage == KWin::InputFilterOrder::LockScreen)
    {
    }

    bool touchMotion(KWin::TouchMotionEvent *) override { return orphaned(); }
    bool touchUp(KWin::TouchUpEvent *) override { return orphaned(); }

private:
    bool orphaned() const
    {
        auto *server = KWin::waylandServer();
        if (!server || (lockBoundary && !server->isScreenLocked())) {
            return false;
        }
        auto *seat = server->seat();
        return seat && !seat->isTouchSequence();
    }

    const bool lockBoundary;
};

// KWin 6.8.4 can finish a three-finger shortcut before a fourth or fifth
// finger lifts. Its remaining events must not reach a client that never
// received the down. Observe both sides without taking over the gesture.
class BeforeShortcut final : public KWin::InputEventFilter
{
public:
    BeforeShortcut() : InputEventFilter(KWin::InputFilterOrder::GlobalShortcut) {}

    bool touchDown(KWin::TouchDownEvent *event) override
    {
        contacts.beforeDown(event->id);
        return false;
    }

    bool touchUp(KWin::TouchUpEvent *event) override
    {
        contacts.beforeUp(event->id);
        return false;
    }

    bool touchCancel() override
    {
        // A synthetic cancel inside GlobalShortcut leaves fingers down.
        if (KWin::input()->touch()->touchPointCount() == 0) {
            contacts.reset();
        }
        return false;
    }

    ShortcutContacts contacts;
};

class AfterShortcut final : public KWin::InputEventFilter
{
public:
    explicit AfterShortcut(ShortcutContacts &state)
        : InputEventFilter(KWin::InputFilterOrder::Effects)
        , contacts(state)
    {
    }

    bool touchDown(KWin::TouchDownEvent *event) override
    {
        contacts.afterDown(event->id);
        return false;
    }

    bool touchMotion(KWin::TouchMotionEvent *event) override
    {
        return contacts.ownsMotion(event->id);
    }

    bool touchUp(KWin::TouchUpEvent *event) override
    {
        return contacts.ownsUp(event->id);
    }

private:
    ShortcutContacts &contacts;
};

// KScreenLocker focuses the password field even while it only paints the
// clock. Observe the first press without consuming it or reading any keys.
class LockWake final : public QObject, public KWin::InputEventSpy
{
public:
    LockWake()
    {
        KWin::input()->installInputEventSpy(this);
    }

    void touchDown(KWin::TouchDownEvent *) override { wake(); }

    void tabletToolTipEvent(KWin::TabletToolTipEvent *event) override
    {
        if (event->type == KWin::TabletToolTipEvent::Press) {
            wake();
        }
    }

    void pointerButton(KWin::PointerButtonEvent *event) override
    {
        if (event->state == KWin::PointerButtonState::Pressed && event->button == Qt::LeftButton
            && KWin::kwinApp()->inputMethod()->mode() == KWin::InputMethod::VirtualKeyboardVisibility::AnyInput) {
            wake();
        }
    }

    void showWhenReady()
    {
        auto *server = KWin::waylandServer();
        auto *method = KWin::kwinApp()->inputMethod();
        if (!pending || !server->isScreenLocked() || !method->isActive()) {
            return;
        }
        auto *surface = server->seat()->focusedTextInputSurface();
        if (!surface || surface->client() != server->screenLockerClientConnection()
            || surface != server->seat()->focusedKeyboardSurface()) {
            return;
        }
        pending = false;
        if (!method->isVisible() && method->shouldShowOnActive() && KWin::kwinApp()->session()->isActive()) {
            method->forceActivate();
        }
    }

    bool waiting = true;

private:
    void wake()
    {
        if (waiting && KWin::kwinApp()->session()->isActive()) {
            waiting = false;
            pending = true;
            // Let the lock filter deliver this press before the panel moves.
            QTimer::singleShot(0, this, [this] { showWhenReady(); });
        }
    }

    bool pending = false;
};

class EffectKeyboard final : public KWin::Plugin, public KWin::InputEventFilter
{
    Q_OBJECT

public:
    EffectKeyboard()
        : KWin::InputEventFilter(KWin::InputFilterOrder::ScreenEdge)
        , component(KWin::effects->qmlEngine(), QUrl::fromLocalFile(QStringLiteral(UKE_EFFECT_KEYBOARD_QML)))
    {
        exitTimeout.setSingleShot(true);
        connect(&exitTimeout, &QTimer::timeout, this, &EffectKeyboard::releaseExit);
        QDBusConnection::sessionBus().connect(QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("/org/uke/PlasmaKeyboardRust"), QStringLiteral("org.uke.PlasmaKeyboardRust"),
            QStringLiteral("PanelActivity"), this, SLOT(panelActivity()));
        KWin::input()->installInputEventFilter(this);
        KWin::input()->installInputEventFilter(&beforeShortcut);
        KWin::input()->installInputEventFilter(&afterShortcut);
        KWin::input()->installInputEventFilter(&lockGuard);
        KWin::input()->installInputEventFilter(&forwardGuard);
        auto *seat = KWin::waylandServer()->seat();
        auto *text = seat->textInputV2();
        connect(text, &KWin::TextInputV2Interface::requestShowInputPanel, this, [this] {
            if (lockWake && lockWake->waiting) {
                KWin::kwinApp()->inputMethod()->hide();
                return;
            }
            // Qt can send show before enable and cursor geometry in one batch.
            auto *window = KWin::Workspace::self()->activeWindow();
            if (window && window->resourceClass() == QLatin1String("krunner")) {
                QTimer::singleShot(0, this, [this, target = QPointer(window)] {
                    if (target && currentSearch(target)) {
                        rememberSearchRequest(target);
                    }
                });
            }
        });
        connect(text, &KWin::TextInputV2Interface::requestHideInputPanel, this, &EffectKeyboard::forgetSearch);
        connect(text, &KWin::TextInputV2Interface::enabledChanged, this, &EffectKeyboard::forgetSearch);
        connect(seat, &KWin::SeatInterface::focusedTextInputSurfaceChanged, this, &EffectKeyboard::forgetSearch);
        connect(KWin::effects, &KWin::EffectsHandler::activeFullScreenEffectChanged, this, &EffectKeyboard::schedule);
        connect(KWin::effects, &KWin::EffectsHandler::screenAboutToLock, this, [this] {
            releaseExit();
            forgetSearch();
            clearGrid();
            keyboardTouches.clear();
            beforeShortcut.contacts.reset();
            clear();
        });
        const auto lockChanged = [this](bool locked) {
            lockWake.reset();
            if (locked && selectedProvider()) {
                lockWake = std::make_unique<LockWake>();
                KWin::kwinApp()->inputMethod()->hide();
            }
            schedule();
        };
        connect(KWin::effects, &KWin::EffectsHandler::screenLockingChanged, this, lockChanged);
        lockChanged(KWin::waylandServer()->isScreenLocked());
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::activeChanged, this, [this](bool active) {
            if (active && lockWake) {
                lockWake->showWhenReady();
            }
        }, Qt::QueuedConnection);
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::cursorRectangleChanged, this, [this] {
            if (KWin::waylandServer()->isScreenLocked()) {
                schedule();
            }
        });
        connect(qGuiApp, &QGuiApplication::focusObjectChanged, this, &EffectKeyboard::schedule);
        connect(KWin::kwinApp()->inputMethod(), &KWin::InputMethod::panelChanged, this, [this] {
            watchPanel();
            publishedSize = {};
            lockSpace = {};
            schedule();
        });
        auto *workspace = KWin::Workspace::self();
        connect(workspace, &KWin::Workspace::outputsChanged, this, &EffectKeyboard::schedule);
        connect(workspace, &KWin::Workspace::activeOutputChanged, this, &EffectKeyboard::schedule);
        const auto watchActive = [this](KWin::Window *window) {
            disconnect(fullscreenWatch);
            if (window) {
                fullscreenWatch = connect(window, &KWin::Window::fullScreenChanged, this, &EffectKeyboard::schedule);
            }
            schedule();
        };
        connect(workspace, &KWin::Workspace::windowActivated, this, watchActive);
        watchActive(workspace->activeWindow());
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
        watchPanel();
        connect(KWin::kwinApp()->session(), &KWin::Session::activeChanged, this, [this] {
            releaseExit();
            schedule();
        });
        schedule();
    }

    ~EffectKeyboard() override
    {
        releaseExit();
        if (KWin::input()) {
            KWin::input()->uninstallInputEventFilter(this);
        }
        clearGrid();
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
        // KWin updates hover before filtering the first contact. Avoid a
        // second stacking-order walk for ordinary application touches.
        // Always hit-test before forwarding, and for subsequent fingers
        // whose positions may differ from the first contact.
        auto *touch = KWin::input()->touch();
        if (!searchWindow && touch->touchPointCount() == 1) {
            auto *hover = touch->hover();
            if (!hover || !hover->surface() || hover->surface()->client() != server->inputMethodConnection()) {
                return false;
            }
        }
        auto *window = KWin::input()->findToplevel(event->pos);
        if (searchWindow) {
            const auto distance = QLineF(event->pos, searchPosition).length();
            const auto cursor = KWin::kwinApp()->inputMethod()->cursorRectangle();
            if (window == searchWindow && !server->seat()->isTouchSequence()
                && distance <= std::max<double>(cursor.height(), QGuiApplication::styleHints()->startDragDistance())
                && currentSearch(window)) {
                searchId = event->id;
                touchStart = event->pos;
                downTime = event->time;
            } else {
                forgetSearch();
            }
        }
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
        if (searchWindow && searchId == event->id
            && QLineF(event->pos, touchStart).length() >= QGuiApplication::styleHints()->startDragDistance()) {
            forgetSearch();
        }
        if (keyboardTouches.isEmpty() || !keyboardTouches.contains(event->id)) {
            return false;
        }
        auto *seat = KWin::waylandServer()->seat();
        seat->setTimestamp(event->time);
        seat->notifyTouchMotion(event->id, event->pos);
        return true;
    }

    bool touchUp(KWin::TouchUpEvent *event) override
    {
        if (searchWindow && searchId == event->id) {
            const auto duration = event->time - downTime;
            auto *method = KWin::kwinApp()->inputMethod();
            const bool request = duration >= std::chrono::microseconds::zero()
                && duration < std::chrono::milliseconds(QGuiApplication::styleHints()->mousePressAndHoldInterval())
                && method->shouldShowOnActive() && currentSearch(searchWindow);
            forgetSearch();
            if (request) {
                method->show();
            }
        }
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
        forgetSearch();
        keyboardTouches.clear();
        return false;
    }

    Q_INVOKABLE void gridOpened(QQuickItem *entry)
    {
        // The client underneath may have been typing before Grid opened.
        // Never leave that client's panel active behind the read-only view.
        QTimer::singleShot(0, this, [this, item = QPointer(entry)] {
            if (item && item == grid && item->isVisible() && gridActive()) {
                auto *method = KWin::kwinApp()->inputMethod();
                if (method->isVisible()) {
                    method->hide();
                }
                clear();
            }
        });
    }

    Q_INVOKABLE void gridFocused(QQuickItem *entry)
    {
        if (!entry || entry != grid || !gridActive() || !effectEditorFocused(entry->window())) {
            return;
        }
        focusEffectEditor(gridScene, entry->window(), KWin::kwinApp()->inputMethod()->shouldShowOnActive());
        schedule();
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

    // KRunner's Qt text-input-v2 client can omit the second show request
    // when a tap follows a mouse click at the same insertion point. Replay
    // only a request actually received from this editor in touch-only mode.
    static bool currentSearch(KWin::Window *window)
    {
        auto *server = KWin::waylandServer();
        auto *method = KWin::kwinApp()->inputMethod();
        return window && window->isActive() && window->surface() && !server->isScreenLocked()
            && !KWin::effects->activeFullScreenEffect() && KWin::kwinApp()->session()->isActive()
            && server->seat()->focusedTextInputSurface() == window->surface()
            && server->seat()->focusedKeyboardSurface() == window->surface()
            && method->mode() == KWin::InputMethod::VirtualKeyboardVisibility::NonMouseInput
            && method->isActive() && !method->isVisible() && selectedProvider();
    }

    void forgetSearch()
    {
        searchWindow = nullptr;
        searchId = -1;
    }

    void rememberSearchRequest(KWin::Window *window)
    {
        forgetSearch();
        auto *seat = KWin::waylandServer()->seat();
        auto *method = KWin::kwinApp()->inputMethod();
        const auto cursor = method->cursorRectangle();
        const auto position = KWin::input()->globalPointer();
        if (!method->shouldShowOnActive() && seat->focusedPointerSurface() == window->surface()
            && !cursor.isEmpty() && std::abs(cursor.center().y() - position.y()) <= cursor.height()) {
            searchWindow = window;
            searchPosition = position;
        }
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

    void focusEffectEditor(KWin::QuickSceneEffect *effect, QQuickWindow *window, bool searchTap = false)
    {
        auto *seat = KWin::waylandServer()->seat();
        if ((!searchTap && !seat->focusedKeyboardSurface()) || !effectEditorFocused(window)) {
            return;
        }
        auto *method = KWin::kwinApp()->inputMethod();
        const bool requested = searchTap || method->isVisible();
        // An old Wayland editor may still send hide/disable on focus loss.
        // Route keys to the effect before presenting the new panel.
        if (seat->focusedKeyboardSurface()) {
            seat->setFocusedKeyboardSurface(nullptr);
        }
        if (requested) {
            QTimer::singleShot(55, this, [effect = QPointer(effect), window = QPointer(window), searchTap] {
                auto *method = KWin::kwinApp()->inputMethod();
                if (effect && window && selectedProvider() && KWin::effects->activeFullScreenEffect() == effect
                    && !KWin::waylandServer()->isScreenLocked() && KWin::kwinApp()->session()->isActive()
                    && !KWin::waylandServer()->seat()->focusedKeyboardSurface()
                    && (!searchTap || method->shouldShowOnActive())
                    && method->isActive() && !method->isVisible() && effectEditorFocused(window)) {
                    method->forceActivate();
                }
            });
        }
    }

    // Leased contacts bypass libinput. Notify idle tracking without injecting
    // keys, moving the cursor or acknowledging a lock screen.
    Q_SLOT void panelActivity()
    {
        if (selectedProvider() && KWin::kwinApp()->session()->isActive()
            && !KWin::waylandServer()->isScreenLocked()) {
            KWin::input()->simulateUserActivity();
            auto *workspace = KWin::Workspace::self();
            if (workspace->dpmsState() != KWin::Workspace::DpmsState::On) {
                workspace->requestDpmsState(KWin::Workspace::DpmsState::On);
            }
        }
    }

    void releaseExit()
    {
        exitTimeout.stop();
        if (exitItem) {
            exitItem->unrefVisible(KWin::WindowItem::PAINT_DISABLED_BY_HIDDEN);
            exitItem = nullptr;
        }
    }

    void watchPanel()
    {
        releaseExit();
        disconnect(hiddenWatch);
        disconnect(exitGeometry);
        auto *dock = KWin::kwinApp()->inputMethod()->panel();
        if (!dock) {
            return;
        }
        hiddenWatch = connect(dock, &KWin::Window::hiddenChanged, this, [this, dock] {
            releaseExit();
            auto *server = KWin::waylandServer();
            if (!dock->isHidden() || dock->isDeleted() || dock->height() <= 1
                || !dock->windowItem() || !dock->surface()
                || (server->isScreenLocked() && (!lockWake || lockWake->waiting))
                || !KWin::kwinApp()->session()->isActive() || !selectedProvider()
                || dock->surface()->client() != server->inputMethodConnection()) {
                return;
            }
            // Keep painting only. Focus, hit testing and work area already
            // belong to the next client. Bound the hold if the IM stalls.
            exitItem = dock->windowItem();
            exitItem->refVisible(KWin::WindowItem::PAINT_DISABLED_BY_HIDDEN);
            exitTimeout.start(600);
        });
        exitGeometry = connect(dock, &KWin::Window::frameGeometryChanged, this, [this, dock] {
            if (dock->height() <= 1) {
                releaseExit();
            }
        });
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

    void alignDesktopPanel(KWin::InputPanelV1Window *dock, KWin::Window *fullscreen,
                           const KWin::RectF &screen, const KWin::RectF &area, bool inEffect)
    {
        auto *method = KWin::kwinApp()->inputMethod();
        const bool visible = !inEffect && method->isVisible() && method->isActive()
            && KWin::kwinApp()->session()->isActive() && !dock->isDeleted()
            && dock->mode() == KWin::InputPanelV1Window::Mode::VirtualKeyboard
            && dock->surface() && dock->surface()->client() == KWin::waylandServer()->inputMethodConnection();
        const bool restore = fullscreenDock == dock && !fullscreen;
        auto *watched = visible && fullscreen ? dock : nullptr;
        if (fullscreenDock != watched) {
            disconnect(dockWatch);
            fullscreenDock = watched;
            if (watched) {
                dockWatch = connect(dock, &KWin::Window::frameGeometryChanged, this, &EffectKeyboard::schedule);
            }
        }
        if (!visible || (!fullscreen && !restore)) {
            return;
        }
        const auto frame = dock->frameGeometry();
        if (!screen.contains(frame.center()) || frame.isEmpty()
            || frame.height() > area.height() || frame.width() > area.width() + 1) {
            return;
        }
        const QPointF origin(area.center().x() - frame.width() / 2, area.bottom() - frame.height());
        if (QLineF(frame.topLeft(), origin).length() < 1) {
            return;
        }
        if (!fullscreen) {
            dock->move(origin);
            return;
        }

        // KWin 6.8 re-applies desktop struts synchronously on frameGeometryChanged
        // via InputMethod::updateInputPanelState -> allow -> resetPosition.
        // Limit the silent move to a translation within the same output, then
        // synchronize rendering, client coordinates and the focused Qt editor.
        const auto buffer = dock->bufferGeometry();
        const auto client = dock->clientGeometry();
        {
            const QSignalBlocker moving(dock);
            dock->move(origin);
        }
        if (auto *item = dock->windowItem()) {
            item->setPosition(dock->pos());
        }
        Q_EMIT dock->bufferGeometryChanged(buffer);
        Q_EMIT dock->clientGeometryChanged(client);
        auto *seat = KWin::waylandServer()->seat();
        if (fullscreen->surface() && fullscreen->surface() == seat->focusedTextInputSurface()) {
            auto overlap = fullscreen->frameGeometry() & dock->frameGeometry();
            overlap.moveTo(fullscreen->mapToLocal(overlap.topLeft()));
            seat->textInputV2()->setInputPanelState(true, overlap);
        }
    }

    void publishArea(KWin::InputPanelV1Window *dock, bool inEffect)
    {
        auto *workspace = KWin::Workspace::self();
        auto *output = workspace->activeOutput();
        if (!output) {
            return;
        }
        auto *active = workspace->activeWindow();
        auto *fullscreen = active && active->isFullScreen() && active->output() == output ? active : nullptr;
        const auto screen = workspace->clientArea(KWin::FullScreenArea, output);
        const auto area = fullscreen || inEffect ? screen : workspace->clientArea(KWin::MaximizeArea, output);
        alignDesktopPanel(dock, fullscreen, screen, area, inEffect);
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
        // Focus, dock and output changes can arrive in bursts even when
        // there is no input panel or desktop effect to update or clear.
        if (!KWin::kwinApp()->inputMethod()->panel() && !KWin::effects->activeFullScreenEffect()
            && !grid && !item && !scene && !panel && points.isEmpty()) {
            return;
        }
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

    bool gridActive() const
    {
        return grid && gridScene && KWin::effects->activeFullScreenEffect() == gridScene
            && !KWin::waylandServer()->isScreenLocked() && KWin::kwinApp()->session()->isActive()
            && selectedProvider();
    }

    void clearGrid()
    {
        if (grid) {
            grid->setVisible(false);
            grid->deleteLater();
        }
        grid = nullptr;
        gridScene = nullptr;
    }

    void watchGrid(KWin::QuickSceneEffect *effect, KWin::QuickSceneView *view)
    {
        if (grid && gridScene == effect && grid->parentItem() == view->contentItem()) {
            return;
        }
        clearGrid();
        auto *root = view->rootItem();
        auto *context = qmlContext(root);
        auto *editor = context ? qobject_cast<QQuickItem *>(context->objectForName(QStringLiteral("searchField"))) : nullptr;
        if (!editor || !root->property("gridVal").isValid() || !editor->property("readOnly").isValid()) {
            return;
        }
        const auto url = component.url().resolved(QUrl(QStringLiteral("GridSearch.qml")));
        QQmlComponent loader(KWin::effects->qmlEngine(), url);
        if (!loader.isReady()) {
            return;
        }
        auto *created = loader.createWithInitialProperties({
            {QStringLiteral("bridge"), QVariant::fromValue(static_cast<QObject *>(this))},
            {QStringLiteral("sceneRoot"), QVariant::fromValue(root)},
            {QStringLiteral("editor"), QVariant::fromValue(editor)},
        });
        grid = qobject_cast<QQuickItem *>(created);
        if (!grid) {
            delete created;
            return;
        }
        gridScene = effect;
        grid->setParent(view->contentItem());
        grid->setParentItem(view->contentItem());
        grid->setZ(9999);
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
                publishArea(nextPanel, nextScene != nullptr);
            }
        }
        if (grid && !gridActive()) {
            clearGrid();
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
        if (effectName.endsWith("OverviewEffect")) {
            watchGrid(nextScene, view);
            if (grid && grid->isVisible()) {
                clear();
                return;
            }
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

    EmptySeatGuard lockGuard{KWin::InputFilterOrder::LockScreen};
    EmptySeatGuard forwardGuard{KWin::InputFilterOrder::Forward};
    BeforeShortcut beforeShortcut;
    AfterShortcut afterShortcut{beforeShortcut.contacts};
    QQmlComponent component;
    QPointer<QQuickItem> grid;
    QPointer<KWin::QuickSceneEffect> gridScene;
    QPointer<QQuickItem> item;
    QPointer<KWin::InputPanelV1Window> panel;
    QPointer<KWin::QuickSceneEffect> scene;
    QSize publishedSize;
    std::unique_ptr<LockWake> lockWake;
    QTimer exitTimeout;
    QPointer<KWin::WindowItem> exitItem;
    QMetaObject::Connection hiddenWatch;
    QMetaObject::Connection exitGeometry;
    QSize lockSpace;
    QPointer<KWin::InputPanelV1Window> fullscreenDock;
    QMetaObject::Connection fullscreenWatch;
    QMetaObject::Connection dockWatch;
    QMetaObject::Connection blurWatch;
    QMetaObject::Connection frameWatch;
    QMetaObject::Connection closeWatch;
    QPointer<KWin::Window> searchWindow;
    QPointF searchPosition;
    QPointF touchStart;
    std::chrono::microseconds downTime{};
    int searchId = -1;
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
