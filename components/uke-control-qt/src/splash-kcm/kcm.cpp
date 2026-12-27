// SPDX-License-Identifier: MIT
#include <KPluginFactory>
#include <KQuickConfigModule>
#include "../splash-settings.hpp"

class UkeSplashModule final : public KQuickConfigModule {
    Q_OBJECT
    Q_PROPERTY(QObject* splash READ splash CONSTANT)
public:
    UkeSplashModule(QObject *parent, const KPluginMetaData &metadata)
        : KQuickConfigModule(parent, metadata) { setButtons(NoAdditionalButton); }
    QObject *splash() { return &settings_; }
private:
    uq::SplashSettings settings_{false, false};
};
K_PLUGIN_CLASS_WITH_JSON(UkeSplashModule, "kcm_uke_splash.json")
#include "kcm.moc"
