// SPDX-License-Identifier: MIT
#include <KCModule>
#include <KCMultiDialog>
#include <KConfig>
#include <KConfigGroup>
#include <KSharedConfig>
#include <KPluginFactory>
#include <QApplication>
#include <QCheckBox>
#include <QComboBox>
#include <QSlider>
#include <QScrollArea>
#include <QSpinBox>
#include <QRadioButton>
#include <QTabWidget>
#include <QTemporaryDir>
#include <QTest>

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
        auto *tabs = dialog.findChild<QTabWidget *>();
        auto *slider = dialog.findChild<QSlider *>("SizeSteps");
        if (!tabs || !slider) return 5;
        auto *device = QTest::createTouchDevice();
        auto *speed = dialog.findChild<QSlider *>("AnimationSpeed");
        auto *duration = dialog.findChild<QSpinBox *>("kcfg_TransitionMs");
        if (!speed || !duration || !speed->isVisible()) return 7;
        auto reveal = [&](QWidget *target) {
            for (auto *parent = target->parentWidget(); parent; parent = parent->parentWidget()) {
                if (auto *scroll = qobject_cast<QScrollArea *>(parent)) {
                    scroll->ensureWidgetVisible(target);
                    app.processEvents();
                    return;
                }
            }
        };
        reveal(speed);
        for (int stop = 0; stop < 9; ++stop) {
            const int x = 9 + qRound((speed->width() - 18) * stop / 8.0);
            const QPoint point(x, speed->height() / 2);
            QTest::touchEvent(speed, device).press(0, point, speed);
            QTest::touchEvent(speed, device).release(0, point, speed);
            app.processEvents();
            if (duration->value() != 500 - stop * 50) return 8;
        }
        tabs->setCurrentIndex(1);
        app.processEvents();
        reveal(slider);
        for (int step = 1; step <= 10; ++step) {
            const int x = 9 + qRound((slider->width() - 18) * (step - 1) / 9.0);
            const QPoint point(x, slider->height() / 2);
            QTest::touchEvent(slider, device).press(0, point, slider);
            QTest::touchEvent(slider, device).release(0, point, slider);
            app.processEvents();
            if (slider->value() != step) return 6;
        }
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
    auto *scale = panel->findChild<QSlider *>("SizeSteps");
    auto *flat = panel->findChild<QRadioButton *>("Parallel");
    auto *motion = panel->findChild<QCheckBox *>("kcfg_Motion");
    auto *remember = panel->findChild<QCheckBox *>("kcfg_RememberOrder");
    if (!remember || !remember->isChecked()) qFatal("Missing order preference");
    auto prefs = KSharedConfig::openConfig("ukestagerc");
    auto *speed = panel->findChild<QSlider *>("AnimationSpeed");
    auto *duration = panel->findChild<QSpinBox *>("kcfg_TransitionMs");
    if (!speed || !duration || duration->value() != 285 || speed->value() != 4 ||
        speed->tickPosition() != QSlider::TicksBelow)
        qFatal("Default speed");
    duration->setValue(317);
    if (speed->value() != 4 || duration->value() != 317) qFatal("Exact duration");
    QTest::keyClick(speed, Qt::Key_Right);
    app.processEvents();
    if (duration->value() != 250 || !kcm->needsSave()) qFatal("Speed adjustment");
    auto *curve = panel->findChild<QComboBox *>("kcfg_MotionCurve");
    if (!curve || curve->count() != 4 || curve->currentIndex() != 0) qFatal("Animation curve defaults");
    curve->setCurrentIndex(1);
    auto *tile = panel->findChild<QCheckBox *>("kcfg_TileOnAdd");
    auto *showAdd = panel->findChild<QCheckBox *>("kcfg_ShowAddButton");
    auto *centerAdd = panel->findChild<QCheckBox *>("kcfg_CenterAddButton");
    if (!tile || !tile->isChecked()) qFatal("Automatic tiling default");
    if (!showAdd || !showAdd->isChecked() || !centerAdd || centerAdd->isChecked()) qFatal("Add button default");
    tile->setChecked(false);
    centerAdd->setChecked(true);
    showAdd->setChecked(false);
    if (centerAdd->isEnabled()) qFatal("Hidden add button placement");
    prefs->group("CardOrder").writeEntry("test", "key");
    prefs->syncNow();
    auto *tilt = panel->findChild<QSlider *>("kcfg_Tilt");
    auto *shared = panel->findChild<QCheckBox *>("kcfg_SharedTilt");
    auto *corners = panel->findChild<QSlider *>("kcfg_CornerRadiusStep");
    if (!corners || corners->value() != 0 || corners->maximum() != 6 ||
        corners->tickInterval() != 1 || corners->tickPosition() != QSlider::TicksBelow)
        qFatal("Corner radius stops");
    corners->setValue(4);
    auto *gap = panel->findChild<QSlider *>("kcfg_Spacing");
    if (!gap || gap->value() != 8 || !tilt || !tilt->isEnabled() || !shared || !shared->isChecked() ||
        !shared->isEnabled()) qFatal("Preview controls");
    if (!tabs || tabs->count() != 5 || !scale || scale->value() != 4 || !flat || flat->isChecked())
        qFatal("Incorrect effect settings");
    if (scale->minimum() != 1 || scale->maximum() != 10) qFatal("Expected exactly ten stops");
    for (int i = 1; i <= 10; ++i) {
        scale->setValue(i);
        app.processEvents();
        kcm->save();
        KConfig config("ukestagerc", KConfig::SimpleConfig);
        if (config.group("Stage").readEntry("PreviewScale", 100) != 60 + 10 * i) qFatal("Incorrect size step");
    }
    auto *keyboard = panel->findChild<QCheckBox *>("kcfg_KeyboardNavigation");
    auto *followMotion = panel->findChild<QCheckBox *>("kcfg_FollowPlasmaMotion");
    if (!keyboard || !keyboard->isChecked() || !followMotion || !followMotion->isChecked())
        qFatal("Keyboard and Plasma motion defaults");
    keyboard->setChecked(false);
    followMotion->setChecked(false);
    auto *desktops = panel->findChild<QCheckBox *>("kcfg_LimitDesktops");
    auto *activities = panel->findChild<QCheckBox *>("kcfg_LimitActivities");
    auto *textDrops = panel->findChild<QCheckBox *>("kcfg_OpenTextDrops");
    auto *returnToDisplay = panel->findChild<QCheckBox *>("kcfg_ReturnToDisplay");
    if (!returnToDisplay || !returnToDisplay->isChecked()) qFatal("Return to display default");
    returnToDisplay->setChecked(false);
    if (!desktops || !desktops->isChecked() || !activities || !activities->isChecked() ||
        !textDrops || textDrops->isChecked()) qFatal("Workspace and drop defaults");
    desktops->setChecked(false);
    activities->setChecked(false);
    textDrops->setChecked(true);
    auto *edge = panel->findChild<QComboBox *>("kcfg_Edge");
    auto *alignment = panel->findChild<QComboBox *>("kcfg_EdgeAlignment");
    auto *display = panel->findChild<QComboBox *>("DisplayChoice");
    auto *icons = panel->findChild<QCheckBox *>("kcfg_ShowIcons");
    if (!edge || !display || !icons || edge->count() != 4 || edge->currentIndex() ||
        display->currentData() != "all" || !icons->isChecked()) qFatal("Missing placement defaults");
    if (!alignment || alignment->count() != 3 || alignment->currentIndex() != 1) qFatal("Edge alignment default");
    display->setCurrentIndex(1);
    app.processEvents();
    if (!kcm->needsSave()) qFatal("Primary display did not enable Apply");
    kcm->save();
    if (prefs->group("Stage").readEntry("Display", QString()) != "primary") qFatal("Primary mode");
    display->addItem("Test display", "DP-42");
    display->setCurrentIndex(display->count() - 1);
    edge->setCurrentIndex(3);
    alignment->setCurrentIndex(2);
    icons->setChecked(false);
    scale->setValue(6);
    remember->setChecked(false);
    motion->setChecked(true);
    flat->click();
    if (tilt->isEnabled() || shared->isEnabled() || !shared->isChecked()) qFatal("Parallel controls");
    for (auto *option : panel->findChildren<QRadioButton *>())
        if (option != flat) option->click();
    if (!tilt->isEnabled() || !shared->isEnabled()) qFatal("Angle must be adjustable");
    shared->setChecked(false);
    tilt->setValue(44);
    gap->setValue(24);
    app.processEvents();
    if (!kcm->needsSave()) qFatal("Edit did not enable Apply");
    kcm->save();
    KConfig kwin("kwinrc", KConfig::SimpleConfig);
    const auto plugins = kwin.group("Plugins");
    if (!plugins.readEntry("ukestageflowEnabled", false) || plugins.readEntry("squashEnabled", true)
        || plugins.hasKey("ukestageEnabled")) qFatal("Animation selection failed");
    KConfig saved("ukestagerc", KConfig::SimpleConfig);
    const auto group = saved.group("Stage");
    if (group.readEntry("KeyboardNavigation", true) || group.readEntry("FollowPlasmaMotion", true))
        qFatal("Keyboard and Plasma motion preferences did not save");
    if (group.readEntry("ReturnToDisplay", true)) qFatal("Return to display preference persistence");
    if (group.readEntry("LimitDesktops", true) || group.readEntry("LimitActivities", true) ||
        !group.readEntry("OpenTextDrops", false)) qFatal("Workspace and drop preferences did not save");
    if (group.readEntry("TransitionMs", 0) != 250) qFatal("Speed not saved");
    if (group.readEntry("MotionCurve", -1) != 1) qFatal("Animation curve persistence");
    if (group.readEntry("TileOnAdd", true)) qFatal("Automatic tiling preference persistence");
    if (group.readEntry("ShowAddButton", true) || !group.readEntry("CenterAddButton", false) || group.readEntry("EdgeAlignment", 1) != 2)
        qFatal("Add button or edge alignment did not save");
    if (group.readEntry("Edge", 0) != 3 || group.readEntry("ShowIcons", true) ||
        group.readEntry("Display", QString()) != "DP-42") qFatal("Placement not saved");
    if (saved.hasGroup("CardOrder") || group.readEntry("RememberOrder", true)) qFatal("Reset saved order");
    if (group.readEntry("CornerRadiusStep", 0) != 4) qFatal("Corner radius preference persistence");
    if (group.readEntry("Tilt", 0) != 44 || group.readEntry("Spacing", 0) != 24)
        qFatal("Spacing or angle was not saved");
    if (group.readEntry("SharedTilt", true)) qFatal("Individual tilt did not save");
    if (group.readEntry("PreviewScale", 0) != 120 || group.readEntry("Flat", false))
        qFatal("Changes were not saved");
    kcm->defaults();
    if (corners->value() != 0) qFatal("Corner radius default");
    if (!keyboard->isChecked() || !followMotion->isChecked()) qFatal("Keyboard and Plasma motion reset");
    if (!desktops->isChecked() || !activities->isChecked() || textDrops->isChecked())
        qFatal("Workspace and drop reset");
    if (curve->currentIndex() != 0 || !tile->isChecked()) qFatal("Animation and tiling defaults");
    if (!showAdd->isChecked() || !centerAdd->isEnabled() || centerAdd->isChecked() || alignment->currentIndex() != 1) qFatal("Position defaults");
    if (edge->currentIndex() || !icons->isChecked() || display->currentData() != "all") qFatal("Placement defaults");
    if (speed->value() != 4 || duration->value() != 285 || scale->value() != 4 || flat->isChecked() || !shared->isChecked() ||
        !remember->isChecked()) qFatal("Defaults failed");
    kcm->load();
    if (edge->currentIndex() != 3 || icons->isChecked() || display->currentData() != "DP-42")
        qFatal("Disconnected display was lost");
    if (speed->value() != 5 || duration->value() != 250 || scale->value() != 6 || flat->isChecked() || shared->isChecked() ||
        remember->isChecked()) qFatal("Reset failed");
    if (curve->currentIndex() != 1 || tile->isChecked()) qFatal("Animation and tiling preferences load");
    if (!centerAdd->isChecked() || alignment->currentIndex() != 2) qFatal("Position preferences load");
    flat->click();
    motion->setChecked(false);
    kcm->save();
    saved.reparseConfiguration();
    if (!group.readEntry("Flat", false) || group.readEntry("SharedTilt", true))
        qFatal("Parallel must preserve the individual tilt preference");
    kwin.reparseConfiguration();
    if (plugins.hasKey("squashEnabled") || plugins.readEntry("ukestageflowEnabled", false))
        qFatal("Animation restore failed");
    return 0;
}
