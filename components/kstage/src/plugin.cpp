// SPDX-License-Identifier: MIT
#include "configsync.h"
#include <KConfigGroup>
#include <KConfigWatcher>
#include <KSharedConfig>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QCryptographicHash>
#include <QQmlExtensionPlugin>
#include <qqml.h>
#include <QWindow>
#include <memory>
#include <map>

extern "C" {
struct Engine;
Engine *stage_new();
void stage_free(Engine *);
void stage_add(Engine *, quint32, quint32);
size_t stage_apply(Engine *, bool, quint32, quint32, quint32);
quint32 stage_member(const Engine *, size_t, size_t);
}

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
    Q_INVOKABLE void park(QObject *window, bool hide) {
        if (!window || window->property("deleted").toBool()) return;
        if (hide) {
            if (window->property("minimized").toBool()) return;
            identify(window);
            parked.insert(window);
            window->setProperty("minimized", true);
            if (!window->property("minimized").toBool()) parked.remove(window);
        } else if (parked.remove(window)) {
            window->setProperty("minimized", false);
        }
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
    Q_INVOKABLE void mask(QWindow *window, int slotsCount, int pitch, int itemWidth, int footer,
                          int top, int gap) {
        if (!window) return;
        QRegion input;
        for (int i = 0; i < slotsCount; ++i)
            input += QRect(0, top + i * pitch + 3, itemWidth, pitch - gap - 6);
        if (footer > 0)
            input += QRect(3, top + slotsCount * pitch + 4, itemWidth - 5, footer - 8);
        // An empty mask would make the whole transparent window interactive.
        if (input.isEmpty()) input += QRect(-2, -2, 1, 1);
        window->setMask(input);
    }

    Q_INVOKABLE QVariantList plan(const QString &scope, const QVariantList &clients,
                                  bool single, int action, QObject *target, QObject *source = nullptr) {
        auto board = boards.find(scope);
        if (board == boards.end()) {
            if (boards.size() >= 64) boards.erase(boards.begin());
            board = boards.emplace(scope, Handle(stage_new(), stage_free)).first;
        }
        Engine *engine = board->second.get();
        QHash<quint32, QObject *> live;
        QHash<QString, quint32> apps;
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
        const auto count = stage_apply(engine, single, action, ids.value(target), ids.value(source));
        QVariantList rows;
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
    }
};
#include "plugin.moc"
