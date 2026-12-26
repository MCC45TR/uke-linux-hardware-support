// SPDX-License-Identifier: MIT
// The greeter holds stdin open only while strong fill is needed. No privileges,
// persistent settings or direct panel access are required.
#include <QCoreApplication>
#include <QDBusConnectionInterface>
#include <QDBusReply>
#include <QElapsedTimer>
#include <poll.h>
#include <unistd.h>

namespace {
const QString service = QStringLiteral("org.kde.ScreenBrightness");
const QString root = QStringLiteral("/org/kde/ScreenBrightness");
const QString display = service + QStringLiteral(".Display");
const QString properties = QStringLiteral("org.freedesktop.DBus.Properties");

QDBusMessage call(const QString &owner, const QString &path, const QString &iface,
                  const QString &method, const QVariantList &args)
{
    auto request = QDBusMessage::createMethodCall(owner, path, iface, method);
    request.setAutoStartService(false);
    request.setArguments(args);
    return QDBusConnection::sessionBus().call(request, QDBus::Block, 350);
}

QVariantMap readDisplay(const QString &owner, const QString &path)
{
    const QDBusReply<QVariantMap> response = call(owner, path, properties, "GetAll", {display});
    return response.value();
}

int waitForEnd(int ms)
{
    pollfd input{STDIN_FILENO, POLLIN, 0};
    return poll(&input, 1, ms);
}
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    QElapsedTimer elapsed;
    elapsed.start();
    auto *bus = QDBusConnection::sessionBus().interface();
    if (!bus || waitForEnd(0) != 0) return 0;
    const auto owner = bus->serviceOwner(service).value();
    if (owner.isEmpty()) return 0;
    QDBusReply<QDBusVariant> reply = call(owner, root, properties, "Get", {service, "DisplaysDBusNames"});
    const auto names = reply.value().variant().toStringList();
    if (names.size() > 8) return 0;
    QString path;
    int original = 0, maximum = 0;
    for (const auto &name : names) {
        const auto candidate = root + "/" + name;
        const auto info = readDisplay(owner, candidate);
        if (!info.value("IsInternal").toBool()) continue;
        if (!path.isEmpty()) return 0;
        path = candidate;
        original = info.value("Brightness").toInt();
        maximum = info.value("MaxBrightness").toInt();
    }
    const int target = qint64(maximum) * 35 / 100;
    if (path.isEmpty() || original <= 0 || original >= target || elapsed.elapsed() > 1200
        || waitForEnd(0) != 0)
        return 0;
    auto set = [&](int level) {
        return call(owner, path, display, "SetBrightness", {level, 1u}); // suppress OSD
    };
    const auto response = set(target);
    if (response.type() == QDBusMessage::ReplyMessage)
        waitForEnd(17000);
    // A timeout can also occur after a successful write. Restore conditionally.
    if (bus->serviceOwner(service).value() == owner) {
        const auto info = readDisplay(owner, path);
        if (info.value("IsInternal").toBool() && info.value("MaxBrightness").toInt() == maximum
            && info.value("Brightness").toInt() == target)
            set(original);
    }
}
