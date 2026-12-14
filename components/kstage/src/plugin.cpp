// SPDX-License-Identifier: MIT
#include "configsync.h"
#include <effect/effectwindow.h>
#include <input_event.h>
#include <input_event_spy.h>
#if __has_include(<wayland/abstract_data_source.h>)
#include <wayland/abstract_data_source.h>
#else
// Fedora 46 installs datasource.h without the header it includes.
#include "kwin-compat/abstract_data_source.h"
#endif
#include <wayland/seat.h>
#include <wayland_server.h>
#include <window.h>
#include <KConfigGroup>
#include <KConfigWatcher>
#include <KSharedConfig>
#include <KStatusNotifierItem>
#include <QAction>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QCryptographicHash>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QIcon>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QMenu>
#include <QProcess>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QWindow>
#include <memory>
#include <map>

// Private EffectWindow data role shared with the Motion script.
constexpr int stageFlightRole = 0x554b45;

extern "C" {
struct Engine;
Engine *stage_new();
void stage_free(Engine *);
void stage_add(Engine *, quint32, quint32);
size_t stage_apply(Engine *, bool, quint32, quint32, quint32, bool);
quint32 stage_member(const Engine *, size_t, size_t);
}

// Observe the compositor's existing file drag. KWin continues to own the
// grab, protocol offers, and delivery to the destination application.
class StageFileDrag : public QObject, private KWin::InputEventSpy {
    Q_OBJECT
    Q_PROPERTY(bool enabled READ enabled WRITE setEnabled NOTIFY enabledChanged)
    Q_PROPERTY(bool active READ active NOTIFY activeChanged)
    Q_PROPERTY(bool locked READ locked NOTIFY lockedChanged)
    Q_PROPERTY(bool watchEscape READ watchEscape WRITE setWatchEscape NOTIFY watchEscapeChanged)
    Q_PROPERTY(QPointF position READ position NOTIFY positionChanged)

    QPointer<KWin::SeatInterface> seat;
    bool listening = true;
    bool watching = false;
    bool escape = false;
    bool registered = false;
    QPointF point;

    void syncSpy() {
        const bool wanted = watching || escape;
        auto *input = KWin::input();
        if (wanted == registered || !input) return;
        registered = wanted;
        if (wanted) input->installInputEventSpy(this);
        else input->uninstallInputEventSpy(this);
    }

    void start() {
        if (!listening || watching || !seat) return;
        const auto *server = KWin::waylandServer();
        const auto *source = seat->dragSource();
        if (!source || !source->mimeTypes().contains(QStringLiteral("text/uri-list")) ||
            !server || server->isScreenLocked() || !KWin::input()) return;
        point = seat->dragPosition();
        watching = true;
        syncSpy();
        Q_EMIT positionChanged();
        Q_EMIT activeChanged();
    }

    void stop() {
        if (!watching) return;
        watching = false;
        syncSpy();
        Q_EMIT activeChanged();
    }

    void update(const QPointF &position) {
        if (point == position) return;
        point = position;
        Q_EMIT positionChanged();
    }

    void pointerMotion(KWin::PointerMotionEvent *event) override {
        if (watching && seat && seat->isDragPointer()) update(event->position);
    }

    void touchMotion(KWin::TouchMotionEvent *event) override {
        if (!watching || !seat || !seat->isDragTouch()) return;
        const auto serial = seat->dragSerial();
        const auto *touch = serial ? seat->touchPointByImplicitGrabSerial(*serial) : nullptr;
        if (touch && touch->id == event->id) update(event->pos);
    }

    void tabletToolAxisEvent(KWin::TabletToolAxisEvent *event) override {
        if (watching && seat && seat->isDragTablet()) update(event->position);
    }

    void keyboardKey(KWin::KeyboardKeyEvent *event) override {
        if (escape && event->key == Qt::Key_Escape && event->state == KWin::KeyboardKeyState::Pressed)
            Q_EMIT escapePressed();
    }

public:
    StageFileDrag() {
        auto *server = KWin::waylandServer();
        if (!server) return;
        seat = server->seat();
        connect(server, &KWin::WaylandServer::lockStateChanged, this, [this] {
            if (locked()) stop();
            Q_EMIT lockedChanged();
        });
        if (!seat) return;
        connect(seat, &KWin::SeatInterface::dragStarted, this, &StageFileDrag::start);
        connect(seat, &KWin::SeatInterface::dragEnded, this, &StageFileDrag::stop);
    }

    ~StageFileDrag() override {
        watching = false;
        escape = false;
        syncSpy();
    }
    bool enabled() const { return listening; }
    void setEnabled(bool value) {
        if (listening == value) return;
        listening = value;
        if (!listening) stop();
        else if (seat && seat->isDrag()) start();
        Q_EMIT enabledChanged();
    }
    bool active() const { return watching; }
    bool locked() const {
        const auto *server = KWin::waylandServer();
        return server && server->isScreenLocked();
    }
    bool watchEscape() const { return escape; }
    void setWatchEscape(bool value) {
        if (escape == value) return;
        escape = value;
        syncSpy();
        Q_EMIT watchEscapeChanged();
    }
    Q_INVOKABLE void cancelDrag() { stop(); }
    QPointF position() const { return point; }

Q_SIGNALS:
    void enabledChanged();
    void activeChanged();
    void lockedChanged();
    void watchEscapeChanged();
    void escapePressed();
    void positionChanged();
};

// This object's lifetime follows the enabled KWin effect, including while
// grouping is paused. The tray and global shortcut use the same QML action.
class StageTray : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.uke.KStage1")
    Q_PROPERTY(QString LoadedVersion READ loadedVersion CONSTANT SCRIPTABLE true)
    Q_PROPERTY(bool running READ running WRITE setRunning NOTIFY runningChanged)

    KStatusNotifierItem *item = new KStatusNotifierItem(QStringLiteral("kstage"), this);
    QAction *toggleAction = nullptr;
    QAction *overviewAction = nullptr;
    const bool turkish = QLocale().language() == QLocale::Turkish;
    bool grouping = true;
    bool exported = false;
    QFileSystemWatcher packageFiles;
    const QString metadata = QStringLiteral(KSTAGE_METADATA);

    void checkInstalledVersion() {
        if (!packageFiles.files().contains(metadata) && QFileInfo::exists(metadata)) packageFiles.addPath(metadata);
        QFile file(metadata);
        QString installed;
        if (file.open(QIODevice::ReadOnly))
            installed = QJsonDocument::fromJson(file.read(32768)).object().value("KPlugin").toObject().value("Version").toString();
        installedVersion = installed;
        updatePresentation();
    }
    QString installedVersion;

    void updatePresentation() {
        toggleAction->setChecked(grouping);
        overviewAction->setEnabled(grouping);
        item->setOverlayIconByName(grouping ? QString() : QStringLiteral("media-playback-pause"));
        QString message = grouping ? (turkish ? "Pencere gruplama açık" : "Window grouping is active")
                                   : (turkish ? "Pencere gruplama duraklatıldı" : "Window grouping is paused");
        if (!installedVersion.isEmpty() && installedVersion != loadedVersion())
            message += QStringLiteral("\n") + (turkish ? QStringLiteral("Kurulu sürüm %1. Yeni bir Plasma oturumu gerekiyor.")
                                                        : QStringLiteral("Version %1 is installed. A new Plasma session is needed.")).arg(installedVersion);
        item->setToolTipSubTitle(message);
    }

    static bool sessionUnlocked() {
        const auto *server = KWin::waylandServer();
        return server && !server->isScreenLocked();
    }

    void requestToggle() {
        if (sessionUnlocked()) Q_EMIT toggleRequested();
        updatePresentation();
    }

public:
    StageTray() {
        const auto icon = QStringLiteral("preferences-system-windows");
        item->setTitle(QStringLiteral("KStage"));
        item->setIconByName(icon);
        item->setToolTipTitle(QStringLiteral("KStage %1").arg(loadedVersion()));
        item->setToolTipIconByName(icon);
        item->setStandardActionsEnabled(false);
        auto *menu = new QMenu;
        toggleAction = menu->addAction(turkish ? "Pencere gruplama" : "Window grouping");
        toggleAction->setCheckable(true);
        overviewAction = menu->addAction(QIcon::fromTheme(QStringLiteral("view-grid")),
                                         turkish ? "Tüm Stage’ler" : "All Stages");
        auto *settingsAction = menu->addAction(QIcon::fromTheme(QStringLiteral("configure")),
                                              turkish ? "KStage Ayarları…" : "KStage Settings…");
        item->setContextMenu(menu);
        connect(toggleAction, &QAction::triggered, this, &StageTray::requestToggle);
        connect(overviewAction, &QAction::triggered, this, [this] {
            if (grouping && sessionUnlocked()) Q_EMIT overviewRequested();
        });
        connect(settingsAction, &QAction::triggered, this, [] {
            if (sessionUnlocked())
                QProcess::startDetached(QStringLiteral("kcmshell6"), {QStringLiteral("kwin/effects/configs/kwin_ukestage_config")});
        });
        connect(item, &KStatusNotifierItem::activateRequested, this, &StageTray::requestToggle);
        connect(&packageFiles, &QFileSystemWatcher::fileChanged, this, &StageTray::checkInstalledVersion);
        connect(&packageFiles, &QFileSystemWatcher::directoryChanged, this, &StageTray::checkInstalledVersion);
        packageFiles.addPath(QFileInfo(metadata).absolutePath());
        checkInstalledVersion();
        exported = QDBusConnection::sessionBus().registerObject(QStringLiteral("/KStage"), this,
            QDBusConnection::ExportScriptableProperties);
        item->setStatus(KStatusNotifierItem::Active);
    }

    ~StageTray() override {
        if (exported) QDBusConnection::sessionBus().unregisterObject(QStringLiteral("/KStage"));
    }

    QString loadedVersion() const { return QStringLiteral(KSTAGE_VERSION); }

    bool running() const { return grouping; }
    void setRunning(bool value) {
        if (grouping == value) return;
        grouping = value;
        updatePresentation();
        Q_EMIT runningChanged();
    }

Q_SIGNALS:
    void runningChanged();
    void toggleRequested();
    void overviewRequested();
};

class CardStageModel : public QObject {
    Q_OBJECT
    using Handle = std::unique_ptr<Engine, decltype(&stage_free)>;
    std::map<QString, Handle> boards;
    QHash<QObject *, quint32> ids;
    QSet<QObject *> parked;
    QSet<QObject *> placed;
    struct Position { QVariant original; QRectF centered; };
    QHash<QObject *, Position> positions;
    quint32 serial = 0;
    KConfigWatcher::Ptr watcher = KConfigWatcher::create(KSharedConfig::openConfig("ukestagerc"));
    QHash<QString, QStringList> sessionOrder;

    static QString fingerprint(const QString &value) {
        return QString::fromLatin1(QCryptographicHash::hash(value.toUtf8(), QCryptographicHash::Sha256).toHex());
    }

    quint32 identify(QObject *window) {
        if (!ids.contains(window)) {
            ids.insert(window, ++serial);
            connect(window, &QObject::destroyed, this, [this, window] {
                parked.remove(window);
                placed.remove(window);
                positions.remove(window);
                ids.remove(window);
            });
        }
        return ids.value(window);
    }

public:
    CardStageModel() {
        connect(watcher.data(), &KConfigWatcher::configChanged, this, &CardStageModel::settingsChanged);
    }
    ~CardStageModel() override { restore(); }
    // KWin autoloads stored shortcuts even when ShortcutHandler.sequence is empty.
    // Only retire the previous release's exact, single assignments once.
    Q_INVOKABLE void retireLegacyKeys() {
        auto compat = watcher->config()->group("Compatibility");
        if (compat.readEntry("UnboundShortcuts", false)) return;
        KConfig keys("kglobalshortcutsrc", KConfig::SimpleConfig);
        const auto group = keys.group("kwin");
        const auto bus = QDBusConnection::sessionBus();
        if (!bus.isConnected()) return;
        qDBusRegisterMetaType<QList<int>>();
        const QMap<QString, QString> old = {
            {"UkeStageToggle", "Meta+Alt+S"},
            {"UkeStageNext", "Meta+Alt+Tab"},
            {"UkeStageDetach", "Meta+Alt+Left"}
        };
        for (auto it = old.cbegin(); it != old.cend(); ++it) {
            const auto entry = group.readEntry(it.key(), QStringList{});
            if (entry.value(0) != it.value()) continue;
            auto message = QDBusMessage::createMethodCall("org.kde.kglobalaccel", "/kglobalaccel",
                                                         "org.kde.KGlobalAccel", "setForeignShortcut");
            message << QStringList{"kwin", it.key(), {}, {}} << QVariant::fromValue(QList<int>{});
            if (!bus.send(message)) return;
        }
        compat.writeEntry("UnboundShortcuts", true);
        syncStageConfig(*watcher->config());
    }
    Q_INVOKABLE QString display() const {
        return watcher->config()->group("Stage").readEntry("Display", QStringLiteral("all"));
    }
    Q_INVOKABLE int number(const QString &key, int fallback, int low, int high) const {
        return qBound(low, watcher->config()->group("Stage").readEntry(key, fallback), high);
    }

    Q_INVOKABLE bool setting(const QString &key, bool fallback) const {
        return watcher->config()->group("Stage").readEntry(key, fallback);
    }
    Q_INVOKABLE bool owned(QObject *window) const { return parked.contains(window); }
    Q_INVOKABLE QString cardKey(const QVariantList &row) const {
        QStringList apps;
        for (const auto &entry : row) {
            auto *w = entry.value<QObject *>();
            if (!w) continue;
            auto app = w->property("desktopFileName").toString();
            if (app.isEmpty()) app = w->property("resourceClass").toString();
            if (!app.isEmpty() && !apps.contains(app)) apps.append(app);
        }
        apps.sort();
        return apps.isEmpty() ? QString() : fingerprint(apps.join(QChar(0)));
    }
    Q_INVOKABLE QStringList order(const QString &scope, bool remember) const {
        if (sessionOrder.contains(scope)) return sessionOrder.value(scope);
        if (!remember) return {};
        return watcher->config()->group("CardOrder").readEntry(fingerprint(scope), QStringList{});
    }
    Q_INVOKABLE void setOrder(const QString &scope, QStringList keys, bool remember) {
        keys.removeAll(QString());
        keys.removeDuplicates();
        if (!sessionOrder.contains(scope) && sessionOrder.size() >= 64) sessionOrder.clear();
        sessionOrder.insert(scope, keys);
        if (!remember) return;
        auto config = watcher->config();
        auto group = config->group("CardOrder");
        if (keys.isEmpty()) group.deleteEntry(fingerprint(scope));
        else group.writeEntry(fingerprint(scope), keys.mid(0, 128));
        syncStageConfig(*config);
    }
    Q_INVOKABLE bool firstPlacement(QObject *window) {
        if (!window || placed.contains(window)) return false;
        identify(window);
        placed.insert(window);
        return true;
    }
    Q_INVOKABLE void center(QObject *window, const QRectF &geometry) {
        if (!window) return;
        const auto original = window->property("frameGeometry");
        if (window->setProperty("frameGeometry", geometry))
            positions.insert(window, {original, geometry});
    }
    Q_INVOKABLE void prepareFlight(KWin::Window *window, const QRectF &rect, int duration, int curve) {
        if (window && window->effectWindow() && rect.isValid())
            window->effectWindow()->setData(stageFlightRole,
                QVariantList{rect.center().x(), rect.center().y(), rect.width(), rect.height(), duration, curve});
    }

    Q_INVOKABLE int park(QObject *window, bool hide) {
        if (!window || window->property("deleted").toBool()) return 0;
        if (hide) {
            if (!window->property("minimized").toBool()) {
                identify(window);
                parked.insert(window);
                window->setProperty("minimized", true);
                if (!window->property("minimized").toBool()) parked.remove(window);
            }
        } else if (parked.remove(window)) {
            window->setProperty("minimized", false);
        }
        auto *client = qobject_cast<KWin::Window *>(window);
        auto *effectWindow = client ? client->effectWindow() : nullptr;
        if (!effectWindow || !effectWindow->data(stageFlightRole).isValid()) return 0;
        const int duration = effectWindow->data(stageFlightRole).toInt();
        effectWindow->setData(stageFlightRole, QVariant());
        return duration;
    }
    Q_INVOKABLE void restore() {
        for (auto it = positions.cbegin(); it != positions.cend(); ++it) {
            auto *w = it.key();
            // Preserve any subsequent user move, resize or tiling decision.
            if (!w->property("deleted").toBool() && !w->property("fullScreen").toBool()
                && !w->property("maximizeMode").toInt() && !w->property("tile").value<QObject *>()
                && w->property("frameGeometry").toRectF() == it->centered)
                w->setProperty("frameGeometry", it->original);
        }
        positions.clear();
        placed.clear();
        const auto saved = parked;
        for (auto *window : saved) {
            if (parked.contains(window)) park(window, false);
        }
        parked.clear();
    }
    Q_INVOKABLE void mask(QWindow *window, const QVariantList &rectangles) {
        if (!window) return;
        QRegion input;
        for (const auto &rect : rectangles) input += rect.toRectF().toAlignedRect();
        // An empty mask would make the whole transparent window interactive.
        if (input.isEmpty()) input += QRect(-2, -2, 1, 1);
        window->setMask(input);
    }

    Q_INVOKABLE QVariantList plan(const QString &scope, const QVariantList &clients,
                                  bool single, int action, QObject *target, QObject *source = nullptr,
                                  bool selectSource = false) {
        auto board = boards.find(scope);
        if (board == boards.end()) {
            if (boards.size() >= 64) boards.erase(boards.begin());
            board = boards.emplace(scope, Handle(stage_new(), stage_free)).first;
        }
        Engine *engine = board->second.get();
        QHash<quint32, QObject *> live;
        QHash<QString, quint32> apps;
        live.reserve(clients.size());
        for (const auto &value : clients) {
            auto *window = value.value<QObject *>();
            if (!window) continue;
            auto name = window->property("desktopFileName").toString();
            if (name.isEmpty()) name = window->property("resourceClass").toString();
            const auto id = identify(window);
            live.insert(id, window);
            if (!apps.contains(name)) apps.insert(name, apps.size() + 1);
            stage_add(engine, id, name.isEmpty() ? 0 : apps[name]);
        }
        const auto count = stage_apply(engine, single, action, ids.value(target), ids.value(source), selectSource);
        QVariantList rows;
        rows.reserve(count);
        for (size_t i = 0; i < count; ++i) {
            QVariantList row;
            for (size_t j = 0; auto id = stage_member(engine, i, j); ++j)
                row << QVariant::fromValue(live.value(id));
            rows.append(QVariant(row));
        }
        return rows;
    }
signals:
    void settingsChanged();
};

class StageCardsPlugin final : public QQmlExtensionPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QQmlExtensionInterface_iid)
public:
    void registerTypes(const char *uri) override {
        qmlRegisterType<CardStageModel>(uri, 1, 0, "StageModel");
        qmlRegisterType<StageFileDrag>(uri, 1, 0, "StageFileDrag");
        qmlRegisterType<StageTray>(uri, 1, 0, "StageTray");
    }
};
#include "plugin.moc"
