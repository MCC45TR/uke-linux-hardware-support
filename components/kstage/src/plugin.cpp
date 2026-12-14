// SPDX-License-Identifier: MIT
#include "configsync.h"
#include <effect/effectwindow.h>
#include <input_event.h>
#include <input_event_spy.h>
#include <options.h>
#if __has_include(<wayland/abstract_data_source.h>)
#include <wayland/abstract_data_source.h>
#else
// Fedora 46 installs datasource.h without the header it includes.
#include "kwin-compat/abstract_data_source.h"
#endif
#include <wayland/seat.h>
#include <wayland_server.h>
#include <window.h>
#include <KApplicationTrader>
#include <KConfigGroup>
#include <KConfigWatcher>
#include <KSharedConfig>
#include <KService>
#include <KStatusNotifierItem>
#include <QPointer>
#include <QAction>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDir>
#include <QCryptographicHash>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QIcon>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QMenu>
#include <QProcess>
#include <QProcessEnvironment>
#include <QStandardPaths>
#include <QTimer>
#include <QUrl>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QWindow>
#include <memory>
#include <map>

// Private EffectWindow data role shared with the Motion script.
constexpr auto panelTaskId = "application/x-orgkdeplasmataskmanager_taskbuttonitem";
constexpr auto panelTaskUrl = "text/x-orgkdeplasmataskmanager_taskurl";
constexpr int stageFlightRole = 0x554b45;
constexpr int stagePlacementRole = 0x554b46;

extern "C" {
struct Engine;
Engine *stage_new();
void stage_free(Engine *);
void stage_add(Engine *, quint32, quint32, bool);
bool stage_is_separated(const Engine *, quint32);
size_t stage_apply(Engine *, bool, quint32, quint32, quint32, bool);
struct StageRow { const quint32 *members; size_t count; };
StageRow stage_row(const Engine *, size_t);
StageRow stage_saved_row(const Engine *, size_t);
void stage_relocate(Engine *, const quint32 *, size_t);
}

// Observe the compositor's existing file drag. KWin continues to own the
// grab, protocol offers, and delivery to the destination application.
class StageFileDrag : public QObject, private KWin::InputEventSpy {
    Q_OBJECT
    Q_PROPERTY(bool enabled READ enabled WRITE setEnabled NOTIFY enabledChanged)
    Q_PROPERTY(bool active READ active NOTIFY activeChanged)
    Q_PROPERTY(bool panelTask READ panelTask NOTIFY activeChanged)
    Q_PROPERTY(bool locked READ locked NOTIFY lockedChanged)
    Q_PROPERTY(bool watchEscape READ watchEscape WRITE setWatchEscape NOTIFY watchEscapeChanged)
    Q_PROPERTY(QPointF position READ position NOTIFY positionChanged)

    QPointer<KWin::SeatInterface> seat;
    bool listening = true;
    bool watching = false;
    bool escape = false;
    bool registered = false;
    QPointF point;
    bool task = false;
    bool dropped = false;
    int serial = 0;
    bool acceptReply = false;
    QProcess receiver;
    QTimer receiverIdle;
    QTimer clearRoute;
    QJsonObject lastRoute;

    void sendRoute(const QJsonObject &route) {
        if (route == lastRoute) return;
        lastRoute = route;
        if (receiver.state() == QProcess::NotRunning && !route.isEmpty()) {
            const auto *server = KWin::waylandServer();
            if (!server) return;
            auto environment = QProcessEnvironment::systemEnvironment();
            environment.insert(QStringLiteral("WAYLAND_DISPLAY"), server->socketName());
            environment.insert(QStringLiteral("QT_QPA_PLATFORM"), QStringLiteral("wayland"));
            environment.remove(QStringLiteral("WAYLAND_SOCKET"));
            receiver.setProcessEnvironment(environment);
            receiver.start(QStringLiteral(KSTAGE_DROP_TARGET), {});
        }
        if (receiver.state() != QProcess::NotRunning)
            receiver.write(QJsonDocument(route).toJson(QJsonDocument::Compact) + '\n');
    }

    void readDrop() {
        while (receiver.canReadLine()) {
            const auto route = QJsonDocument::fromJson(receiver.readLine(160 * 1024)).object();
            if (!acceptReply || !listening || locked() || route.value("serial").toInt() != serial) continue;
            acceptReply = false;
            Q_EMIT panelDropped(route.toVariantMap());
        }
    }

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
        if (!source || !server || server->isScreenLocked() || !KWin::input()) return;
        const auto types = source->mimeTypes();
        task = types.contains(QLatin1StringView(panelTaskId)) || types.contains(QLatin1StringView(panelTaskUrl));
        if (!task && !types.contains(QStringLiteral("text/uri-list"))) return;
        ++serial;
        acceptReply = true;
        receiverIdle.stop();
        clearRoute.stop();
        point = seat->dragPosition();
        dropped = false;
        watching = true;
        syncSpy();
        Q_EMIT positionChanged();
        Q_EMIT activeChanged();
    }

    void stop() {
        if (!watching) return;
        watching = false;
        if (receiver.state() != QProcess::NotRunning) {
            clearRoute.start();
            receiverIdle.start();
        }
        syncSpy();
        Q_EMIT finished(dropped);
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
        clearRoute.setSingleShot(true);
        clearRoute.setInterval(120);
        connect(&clearRoute, &QTimer::timeout, this, [this] { sendRoute({}); });
        receiverIdle.setSingleShot(true);
        receiver.setStandardErrorFile(QProcess::nullDevice());
        receiverIdle.setInterval(1500);
        connect(&receiverIdle, &QTimer::timeout, &receiver, &QProcess::closeWriteChannel);
        connect(&receiver, &QProcess::readyReadStandardOutput, this, &StageFileDrag::readDrop);
        connect(&receiver, &QProcess::errorOccurred, this, [this] { lastRoute = {}; });
        auto *server = KWin::waylandServer();
        if (!server) return;
        seat = server->seat();
        connect(server, &KWin::WaylandServer::lockStateChanged, this, [this] {
            if (locked()) cancelDrag();
            Q_EMIT lockedChanged();
        });
        if (!seat) return;
        connect(seat, &KWin::SeatInterface::dragStarted, this, &StageFileDrag::start);
        connect(seat, &KWin::SeatInterface::dragDropped, this, [this] { dropped = true; });
        connect(seat, &KWin::SeatInterface::dragEnded, this, &StageFileDrag::stop);
    }

    ~StageFileDrag() override {
        watching = false;
        escape = false;
        syncSpy();
        if (receiver.state() != QProcess::NotRunning) {
            receiver.disconnect(this);
            receiver.closeWriteChannel();
            if (!receiver.waitForFinished(50)) receiver.kill();
        }
    }
    bool enabled() const { return listening; }
    void setEnabled(bool value) {
        if (listening == value) return;
        listening = value;
        if (!listening) cancelDrag();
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
    bool panelTask() const { return watching && task; }
    Q_INVOKABLE void cancelDrag() { acceptReply = false; stop(); sendRoute({}); }
    Q_INVOKABLE void offer(const QString &output, const QVariantList &zones) {
        if (!watching || locked() || output.isEmpty() || zones.isEmpty()) {
            sendRoute({});
            return;
        }
        sendRoute({{"screen", output}, {"zones", QJsonArray::fromVariantList(zones)},
                   {"serial", serial}, {"taskDrag", task}});
    }
    Q_INVOKABLE QString launcher(const QString &value) const {
        const QUrl url(value);
        QString id;
        if (url.scheme() == QStringLiteral("applications")) {
            id = url.path();
            if (id.startsWith('/')) id.remove(0, 1);
        } else if (url.isLocalFile()) {
            id = QFileInfo(url.toLocalFile()).fileName();
        } else {
            return {};
        }
        if (!id.endsWith(QStringLiteral(".desktop")) || id.contains('/')) return {};
        const auto service = KService::serviceByStorageId(id);
        if (!service || !service->isApplication() || service->noDisplay()) return {};
        if (url.isLocalFile()) {
            const QString path = service->entryPath();
            const auto installed = QDir::isAbsolutePath(path) ? path :
                QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("applications/") + path);
            if (installed.isEmpty() || QFileInfo(url.toLocalFile()).canonicalFilePath() != QFileInfo(installed).canonicalFilePath())
                return {};
        }
        return service->desktopEntryName();
    }
    Q_INVOKABLE bool launch(const QString &app) const {
        if (app.isEmpty() || locked()) return false;
        return QProcess::startDetached(QStringLiteral("/usr/bin/kstart"), {QStringLiteral("--application"), app});
    }
    Q_INVOKABLE void openText(const QStringList &urls) const {
        if (locked() || urls.isEmpty()) return;
        const auto editor = KApplicationTrader::preferredService(QStringLiteral("text/plain"));
        if (!editor) return;
        for (const auto &value : urls) {
            const QUrl url(value);
            if (!url.isLocalFile() || (!url.host().isEmpty() && url.host() != QStringLiteral("localhost"))) continue;
            const QFileInfo file(url.toLocalFile());
            if (!file.isFile() || file.isExecutable() || file.suffix().compare(QStringLiteral("txt"), Qt::CaseInsensitive))
                continue;
            QProcess::startDetached(QStringLiteral("/usr/bin/kstart"),
                {QStringLiteral("--application"), editor->desktopEntryName(), QStringLiteral("--url"),
                 QUrl::fromLocalFile(file.absoluteFilePath()).toString()});
        }
    }
    QPointF position() const { return point; }

Q_SIGNALS:
    void enabledChanged();
    void activeChanged();
    void finished(bool dropped);
    void lockedChanged();
    void watchEscapeChanged();
    void escapePressed();
    void positionChanged();
    void panelDropped(const QVariantMap &drop);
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
        QString message = grouping ? (turkish ? "Stage’ler açık · Kapatmak için tıklayın" : "Stages are on · Click to turn off")
                                   : (turkish ? "Stage’ler kapalı · Açmak için tıklayın" : "Stages are off · Click to turn on");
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
        toggleAction = menu->addAction(turkish ? "Stage’leri aç/kapat" : "Toggle Stages");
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
    Q_PROPERTY(double animationFactor READ animationFactor NOTIFY animationFactorChanged)
    using Handle = std::unique_ptr<Engine, decltype(&stage_free)>;
    struct ScopeBoard {
        Handle engine;
        QString orderKey;
    };
    std::map<QString, ScopeBoard> boards;
    QHash<QObject *, quint32> ids;
    QSet<QObject *> parked;
    QSet<QObject *> placed;
    QSet<QObject *> separated;
    struct Position { QVariant original; QRectF centered; };
    QHash<QObject *, Position> positions;
    quint32 serial = 0;
    KConfigWatcher::Ptr watcher = KConfigWatcher::create(KSharedConfig::openConfig("ukestagerc"));
    QHash<QString, QStringList> sessionOrder;

    static QString fingerprint(const QString &value) {
        return QString::fromLatin1(QCryptographicHash::hash(value.toUtf8(), QCryptographicHash::Sha256).toHex());
    }

    QString orderKey(const QString &scope) {
        auto board = boards.find(scope);
        if (board == boards.end()) return fingerprint(scope);
        auto &key = board->second.orderKey;
        if (key.isEmpty()) key = fingerprint(scope);
        return key;
    }

    quint32 identify(QObject *window) {
        const auto existing = ids.constFind(window);
        if (existing != ids.cend()) return existing.value();
        const auto id = ++serial;
        ids.insert(window, id);
        connect(window, &QObject::destroyed, this, [this, window] {
            parked.remove(window);
            placed.remove(window);
            separated.remove(window);
            positions.remove(window);
            ids.remove(window);
        });
        return id;
    }

public:
    CardStageModel() {
        if (KWin::options)
            connect(KWin::options, &KWin::Options::animationSpeedChanged, this, &CardStageModel::animationFactorChanged);
        connect(watcher.data(), &KConfigWatcher::configChanged, this, &CardStageModel::settingsChanged);
    }
    ~CardStageModel() override { restore(); }
    double animationFactor() const {
        return KWin::options ? qBound(0.0, KWin::options->animationTimeFactor(), 16.0) : 1.0;
    }
    Q_INVOKABLE QVariantList savedGroups(const QString &scope) const {
        const auto it = boards.find(scope);
        if (it == boards.end()) return {};
        QHash<quint32, QObject *> windows;
        for (auto id = ids.cbegin(); id != ids.cend(); ++id) windows.insert(id.value(), id.key());
        QVariantList groups;
        for (size_t index = 0; ; ++index) {
            const auto view = stage_saved_row(it->second.engine.get(), index);
            if (!view.count) break;
            QVariantList row;
            row.reserve(view.count);
            for (size_t i = 0; i < view.count; ++i)
                if (auto *window = windows.value(view.members[i])) row.append(QVariant::fromValue(window));
            if (!row.isEmpty()) groups.append(QVariant(row));
        }
        return groups;
    }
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
    Q_INVOKABLE QString appLabel(const QString &app) const {
        const auto id = app.endsWith(QStringLiteral(".desktop")) ? app : app + QStringLiteral(".desktop");
        const auto service = KService::serviceByStorageId(id);
        return service ? service->name() : app;
    }
    Q_INVOKABLE bool clientWindow(KWin::Window *window) const {
        return window && !window->isInternal();
    }
    Q_INVOKABLE bool hiddenByDesktop(KWin::Window *window) const {
        return window && window->isHiddenByShowDesktop();
    }
    Q_INVOKABLE bool owned(QObject *window) const { return parked.contains(window); }
    Q_INVOKABLE void startWithSeparateWindows(const QVariantList &windows) {
        boards.clear();
        separated.clear();
        for (const auto &value : windows) {
            if (auto *window = value.value<QObject *>()) {
                identify(window);
                separated.insert(window);
            }
        }
    }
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
    Q_INVOKABLE QStringList order(const QString &scope, bool remember) {
        const auto active = sessionOrder.constFind(scope);
        if (active != sessionOrder.cend()) return active.value();
        if (!remember) return {};
        return watcher->config()->group("CardOrder").readEntry(orderKey(scope), QStringList{});
    }
    Q_INVOKABLE void setOrder(const QString &scope, QStringList keys, bool remember) {
        keys.removeAll(QString());
        keys.removeDuplicates();
        if (!sessionOrder.contains(scope) && sessionOrder.size() >= 64) sessionOrder.clear();
        sessionOrder.insert(scope, keys);
        if (!remember) return;
        auto config = watcher->config();
        auto group = config->group("CardOrder");
        const auto key = orderKey(scope);
        if (keys.isEmpty()) group.deleteEntry(key);
        else group.writeEntry(key, keys.mid(0, 128));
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
    Q_INVOKABLE QRectF restoredFrame(KWin::Window *window) const {
        return window ? QRectF(window->geometryRestore()) : QRectF();
    }
    Q_INVOKABLE void restoreMaximize(KWin::Window *window, int mode, const QRectF &frame) {
        if (window) window->maximize(static_cast<KWin::MaximizeMode>(mode), frame);
    }
    Q_INVOKABLE void prepareFlight(KWin::Window *window, const QRectF &rect, int duration, int curve) {
        setFlight(window, rect, duration, curve, false);
    }

    Q_INVOKABLE void prepareQuadFlight(KWin::Window *window, const QRectF &rect, int duration, int curve) {
        setFlight(window, rect, duration, curve, true);
    }

    static void setFlight(KWin::Window *window, const QRectF &rect, int duration, int curve, bool overlay) {
        if (window && window->effectWindow() && rect.isValid()) {
            QVariantList data{rect.center().x(), rect.center().y(), rect.width(), rect.height(), duration, curve};
            if (overlay) data.append(true);
            window->effectWindow()->setData(stageFlightRole, data);
        }
    }

    Q_INVOKABLE void setPlacementMode(QObject *object, bool enabled) {
        auto *window = qobject_cast<KWin::Window *>(object);
        auto *effect = window ? window->effectWindow() : nullptr;
        if (!effect) return;
        const int depth = effect->data(stagePlacementRole).toInt();
        const int next = qMax(0, depth + (enabled ? 1 : -1));
        if (next != depth)
            effect->setData(stagePlacementRole, next ? QVariant(next) : QVariant());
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
        // The mode can also be unloaded directly by KWin, without a tray toggle.
        auto restored = parked;
        for (auto it = positions.cbegin(); it != positions.cend(); ++it) restored.insert(it.key());
        QList<QPointer<QObject>> placement;
        for (auto *window : restored) {
            placement.append(QPointer<QObject>(window));
            setPlacementMode(window, true);
        }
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
        for (const auto &window : placement)
            if (window) setPlacementMode(window, false);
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
                                  bool selectSource = false, const QStringList &contexts = {},
                                  const QVariantList &relocated = {}) {
        auto board = boards.find(scope);
        if (board == boards.end()) {
            if (boards.size() >= 64) boards.erase(boards.begin());
            board = boards.emplace(scope, ScopeBoard{Handle(stage_new(), stage_free), {}}).first;
        }
        Engine *engine = board->second.engine.get();
        QHash<quint32, QObject *> live;
        QHash<QString, quint32> apps;
        live.reserve(clients.size());
        for (qsizetype i = 0; i < clients.size(); ++i) {
            const auto &value = clients[i];
            auto *window = value.value<QObject *>();
            if (!window) continue;
            auto name = window->property("desktopFileName").toString();
            if (name.isEmpty()) name = window->property("resourceClass").toString();
            if (!name.isEmpty() && i < contexts.size()) name += QChar(0) + contexts[i];
            const auto id = identify(window);
            live.insert(id, window);
            quint32 app = 0;
            if (!name.isEmpty()) {
                const auto existing = apps.constFind(name);
                if (existing != apps.cend()) app = existing.value();
                else {
                    app = apps.size() + 1;
                    apps.insert(name, app);
                }
            }
            stage_add(engine, id, app, separated.contains(window));
        }
        for (const auto &entry : relocated) {
            const auto row = entry.toList();
            QList<quint32> members;
            members.reserve(row.size());
            for (const auto &member : row) {
                const auto id = ids.value(member.value<QObject *>());
                if (id && live.contains(id)) members.append(id);
            }
            if (!members.isEmpty()) stage_relocate(engine, members.constData(), members.size());
        }
        const auto count = stage_apply(engine, single, action, ids.value(target), ids.value(source), selectSource);
        if (action == 8) {
            // Keep explicitly split windows separate when their display or workspace changes.
            for (auto it = live.cbegin(); it != live.cend(); ++it)
                if (stage_is_separated(engine, it.key())) separated.insert(it.value());
        }
        QVariantList rows;
        rows.reserve(count);
        for (size_t i = 0; i < count; ++i) {
            const auto view = stage_row(engine, i);
            QVariantList row;
            row.reserve(view.count);
            for (size_t j = 0; j < view.count; ++j)
                row << QVariant::fromValue(live.value(view.members[j]));
            rows.append(QVariant(row));
        }
        return rows;
    }
signals:
    void settingsChanged();
    void animationFactorChanged();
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
