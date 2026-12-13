// SPDX-License-Identifier: MIT
#include <KCModule>
#include <KCMultiDialog>
#include <KConfig>
#include <KConfigGroup>
#include <KPluginFactory>
#include <QApplication>
#include <QCheckBox>
#include <QSpinBox>
#include <QTabWidget>
#include <QTemporaryDir>

int main(int argc, char **argv) {
    QTemporaryDir config;
    if (!config.isValid()) return 1;
    qputenv("XDG_CONFIG_HOME", config.path().toUtf8());
    QApplication app(argc, argv);
    if (argc == 2) {
        const auto effect = KPluginMetaData::fromJsonFile(QString::fromLocal8Bit(argv[1]));
        const auto configName = effect.value("X-KDE-ConfigModule");
        if (configName.isEmpty()) return 2;
        KCMultiDialog dialog;
        if (!dialog.addModule(KPluginMetaData("kwin/effects/configs/" + configName))) return 3;
        dialog.open();
        app.processEvents();
        if (dialog.hasError() || !dialog.findChild<QCheckBox *>("kcfg_GroupButton")) return 4;
        return 0;
    }
    QWidget host;
    const auto module = KPluginFactory::instantiatePlugin<KCModule>(
        KPluginMetaData("kwin/effects/configs/kwin_ukestage_config"), &host);
    if (!module.plugin) qFatal("%s", qPrintable(module.errorString));
    auto *kcm = module.plugin;
    kcm->load();
    auto *panel = kcm->widget();
    auto *tabs = panel->findChild<QTabWidget *>();
    auto *scale = panel->findChild<QSpinBox *>("kcfg_PreviewScale");
    auto *flat = panel->findChild<QCheckBox *>("kcfg_Flat");
    auto *motion = panel->findChild<QCheckBox *>("kcfg_Motion");
    if (!tabs || tabs->count() != 3 || !scale || scale->value() != 100 || !flat || !flat->isChecked())
        qFatal("Incorrect effect settings");
    scale->setValue(120);
    motion->setChecked(true);
    flat->setChecked(false);
    app.processEvents();
    if (!kcm->needsSave()) qFatal("Edit did not enable Apply");
    kcm->save();
    KConfig kwin("kwinrc", KConfig::SimpleConfig);
    const auto plugins = kwin.group("Plugins");
    if (!plugins.readEntry("ukestageflowEnabled", false) || plugins.readEntry("squashEnabled", true)
        || plugins.hasKey("ukestageEnabled")) qFatal("Animation selection failed");
    KConfig saved("ukestagerc", KConfig::SimpleConfig);
    const auto group = saved.group("Stage");
    if (group.readEntry("PreviewScale", 0) != 120 || group.readEntry("Flat", true))
        qFatal("Changes were not saved");
    kcm->defaults();
    if (scale->value() != 100 || !flat->isChecked()) qFatal("Defaults failed");
    kcm->load();
    if (scale->value() != 120 || flat->isChecked()) qFatal("Reset failed");
    motion->setChecked(false);
    kcm->save();
    kwin.reparseConfiguration();
    if (plugins.hasKey("squashEnabled") || plugins.readEntry("ukestageflowEnabled", false))
        qFatal("Animation restore failed");
    return 0;
}
