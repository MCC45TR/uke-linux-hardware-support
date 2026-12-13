// SPDX-License-Identifier: MIT

#include <KPluginFactory>
#include <KPluginMetaData>
#include <QCoreApplication>
#include <QDir>
#include <QEvent>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>
#include <QtGlobal>
#include <systemstats/SensorContainer.h>
#include <systemstats/SensorObject.h>
#include <systemstats/SensorPlugin.h>
#include <systemstats/SensorProperty.h>
#include <cassert>
#include <cmath>
#include <cstdio>
#include <memory>

namespace {
std::unique_ptr<KSysGuard::SensorPlugin> load(const char *path, const QVariantList &args = {})
{
    const KPluginMetaData metadata(QString::fromLocal8Bit(path));
    assert(metadata.isValid());
    auto result = KPluginFactory::instantiatePlugin<KSysGuard::SensorPlugin>(metadata, nullptr, args);
    assert(result.plugin);
    assert(result.plugin->providerName() == QStringLiteral("uke-adreno"));
    return std::unique_ptr<KSysGuard::SensorPlugin>(result.plugin);
}

KSysGuard::SensorContainer *group(KSysGuard::SensorPlugin &plugin)
{
    const auto containers = plugin.containers();
    assert(containers.size() == 1);
    assert(containers.first()->id() == QStringLiteral("adreno"));
    return containers.first();
}

void write(const QString &path, const QByteArray &bytes)
{
    QFile file(path);
    assert(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
    assert(file.write(bytes) == bytes.size());
    assert(file.flush());
}
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    assert(argc == 3);
    if (QByteArray(argv[2]) == "production") {
        auto production = load(argv[1]);
        group(*production);
        production->update();
        return 0;
    }
    assert(QByteArray(argv[2]) == "fixture");

    QTemporaryDir fixture;
    assert(fixture.isValid());
    QDir tree(fixture.path());
    assert(tree.mkpath(QStringLiteral("adreno")));
    assert(tree.mkpath(QStringLiteral("bus/alpha/device")));
    assert(tree.mkpath(QStringLiteral("bus/zeta/device")));
    assert(tree.mkpath(QStringLiteral("bus/foreign")));
    for (const auto &name : {QStringLiteral("alpha"), QStringLiteral("zeta")}) {
        const auto base = tree.filePath(QStringLiteral("bus/") + name);
        assert(QFile::link(tree.filePath(QStringLiteral("adreno")), base + QStringLiteral("/device/driver")));
        assert(QFileInfo(base + QStringLiteral("/device/driver")).canonicalFilePath()
            == QFileInfo(tree.filePath(QStringLiteral("adreno"))).canonicalFilePath());
        write(base + QStringLiteral("/gpu_engine_ns"), QByteArray("100\n"));
        write(base + QStringLiteral("/cur_freq"), name == QStringLiteral("alpha")
            ? QByteArray("400000000\n") : QByteArray("800000000\n"));
    }
    write(tree.filePath(QStringLiteral("bus/foreign/gpu_engine_ns")), QByteArray("800\n"));

    assert(qputenv("UKE_ADRENO_TEST_DEVFREQ", QFile::encodeName(tree.filePath(QStringLiteral("bus")))));
    auto plugin = load(argv[1]);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
    auto *container = group(*plugin);
    assert(container->objects().size() == 2);
    auto *first = container->object(QStringLiteral("gpu0"));
    auto *second = container->object(QStringLiteral("gpu1"));
    assert(first && second);
    auto *activity = first->sensor(QStringLiteral("usage"));
    auto *firstClock = first->sensor(QStringLiteral("coreFrequency"));
    auto *secondClock = second->sensor(QStringLiteral("coreFrequency"));
    assert(activity && firstClock && secondClock);
    assert(activity->path() == QStringLiteral("adreno/gpu0/usage"));
    assert(firstClock->path() == QStringLiteral("adreno/gpu0/coreFrequency"));
    assert(activity->info().unit == KSysGuard::UnitPercent);
    assert(firstClock->info().unit == KSysGuard::UnitMegaHertz);
    assert(activity->info().min == 0.0 && activity->info().max == 100.0);
    plugin->update();
    assert(std::isnan(activity->value().toDouble()));
    assert(std::isnan(firstClock->value().toDouble()));
    firstClock->subscribe();
    secondClock->subscribe();
    activity->subscribe();
    plugin->update();
    assert(firstClock->value().toDouble() == 400.0);
    assert(secondClock->value().toDouble() == 800.0);
    assert(std::isnan(activity->value().toDouble()));
    plugin->update();
    assert(activity->value().toDouble() == 0.0);

    activity->unsubscribe();
    firstClock->unsubscribe();
    plugin->update();
    write(tree.filePath(QStringLiteral("bus/alpha/gpu_engine_ns")), QByteArray("1000000000000\n"));
    write(tree.filePath(QStringLiteral("bus/alpha/cur_freq")), QByteArray(129, '1'));
    activity->subscribe();
    firstClock->subscribe();
    plugin->update();
    assert(std::isnan(activity->value().toDouble()));
    assert(std::isnan(firstClock->value().toDouble()));
    std::puts("Adreno Qt plugin preserved the sensor IDs, units, subscriptions and Rust sampling.");
}
