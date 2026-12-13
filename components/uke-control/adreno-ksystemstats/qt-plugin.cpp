// SPDX-License-Identifier: MIT
// Qt/KPluginFactory ABI adapter. Uke discovers, describes and samples sensors in Rust.

#include <KPluginFactory>
#ifdef UKE_ADRENO_PLUGIN_FIXTURE
#include <QByteArray>
#endif
#include <systemstats/SensorContainer.h>
#include <systemstats/SensorObject.h>
#include <systemstats/SensorPlugin.h>
#include <systemstats/SensorProperty.h>
#include <cstdint>
#include <memory>

namespace {
struct Property {
    const char *id;
    const char *name;
    const char *description;
    double initial;
    std::uint8_t unit;
    bool range;
    double minimum;
    double maximum;
};

struct SensorApi {
    void *(*group)(void *, const char *, const char *);
    void *(*object)(void *, const char *, const char *);
    void *(*property)(void *, const Property *);
    bool (*subscribed)(void *);
    void (*publish)(void *, double);
};

constexpr SensorApi api{
    [](void *host, const char *id, const char *name) -> void * {
        return new KSysGuard::SensorContainer(QString::fromUtf8(id), QString::fromUtf8(name),
            static_cast<KSysGuard::SensorPlugin *>(host));
    },
    [](void *host, const char *id, const char *name) -> void * {
        return new KSysGuard::SensorObject(QString::fromUtf8(id), QString::fromUtf8(name),
            static_cast<KSysGuard::SensorContainer *>(host));
    },
    [](void *host, const Property *property) -> void * {
        auto *sensor = new KSysGuard::SensorProperty(QString::fromUtf8(property->id),
            QString::fromUtf8(property->name), property->initial, static_cast<KSysGuard::SensorObject *>(host));
        sensor->setDescription(QString::fromUtf8(property->description));
        sensor->setUnit(property->unit == 1 ? KSysGuard::UnitPercent : KSysGuard::UnitMegaHertz);
        if (property->range) {
            sensor->setMin(property->minimum);
            sensor->setMax(property->maximum);
        }
        return sensor;
    },
    [](void *sensor) { return static_cast<KSysGuard::SensorProperty *>(sensor)->isSubscribed(); },
    [](void *sensor, double value) { static_cast<KSysGuard::SensorProperty *>(sensor)->setValue(value); },
};
}

struct Runtime;
extern "C" Runtime *uke_adreno_create(void *, const SensorApi *, const char *);
extern "C" void uke_adreno_update(const Runtime *);
extern "C" void uke_adreno_destroy(Runtime *);
extern "C" const char *uke_adreno_name();

class AdrenoPlugin final : public KSysGuard::SensorPlugin
{
    Q_OBJECT
public:
    AdrenoPlugin(QObject *parent, const QVariantList &args)
        : KSysGuard::SensorPlugin(parent, args)
        , runtime_(uke_adreno_create(static_cast<KSysGuard::SensorPlugin *>(this), &api, fixturePath()),
              uke_adreno_destroy)
    {
    }

    QString providerName() const override { return QString::fromUtf8(uke_adreno_name()); }
    void update() override { uke_adreno_update(runtime_.get()); }

private:
    const char *fixturePath()
    {
#ifdef UKE_ADRENO_PLUGIN_FIXTURE
        fixturePath_ = qgetenv("UKE_ADRENO_TEST_DEVFREQ");
        return fixturePath_.isEmpty() ? nullptr : fixturePath_.constData();
#else
        return nullptr;
#endif
    }
#ifdef UKE_ADRENO_PLUGIN_FIXTURE
    QByteArray fixturePath_;
#endif
    std::unique_ptr<Runtime, decltype(&uke_adreno_destroy)> runtime_;
};

K_PLUGIN_CLASS_WITH_JSON(AdrenoPlugin, "plugin.json")
#include "qt-plugin.moc"
