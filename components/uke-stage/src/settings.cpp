// SPDX-License-Identifier: MIT
#include <KConfig>
#include <KConfigGroup>
#include <QApplication>
#include <QCheckBox>
#include <QCommandLineParser>
#include <QDBusInterface>
#include <QDBusConnection>
#include <QDialog>
#include <QDialogButtonBox>
#include <QLabel>
#include <QMessageBox>
#include <QPushButton>
#include <QVBoxLayout>

int stageSettings();
#ifndef UKE_STAGE_DIALOG_TEST
int main(int argc, char **argv) {
    QApplication app(argc, argv);
    app.setApplicationName("uke-stage");
    app.setApplicationVersion(STAGE_VERSION);
    app.setDesktopFileName("org.uke.stage");
    QCommandLineParser cli;
    cli.addHelpOption();
    cli.addVersionOption();
    cli.process(app);

    return stageSettings();
}
#endif

int stageSettings() {
    const bool tr = QLocale().language() == QLocale::Turkish;
    QDialog window;
    window.setWindowTitle(QStringLiteral("Uke Stage %1").arg(QCoreApplication::applicationVersion()));
    window.setWindowIcon(QIcon::fromTheme("preferences-system-windows"));
    auto *layout = new QVBoxLayout(&window);
    layout->setContentsMargins(22, 20, 22, 18);
    layout->setSpacing(12);

    KConfig config("kwinrc", KConfig::SimpleConfig);
    KConfig preferences("ukestagerc", KConfig::SimpleConfig);
    auto plugins = config.group("Plugins");
    auto options = preferences.group("Stage");
    auto checkbox = [&](const QString &label, bool checked) {
        auto *item = new QCheckBox(label);
        item->setChecked(checked);
        layout->addWidget(item);
        return item;
    };
    auto *enabled = checkbox(tr ? "Uke Stage’i etkinleştir" : "Enable Uke Stage",
                             plugins.readEntry("ukestageEnabled", false));
    auto font = enabled->font();
    font.setBold(true);
    font.setPointSizeF(font.pointSizeF() + 2);
    enabled->setFont(font);
    auto *recent = checkbox(tr ? "Son grupları sol kenarda göster" : "Show recent groups at the left edge",
                            options.readEntry("Recent", true));
    auto *single = checkbox(tr ? "Her uygulamadan tek pencere göster" : "Show one window per application",
                            options.readEntry("Single", false));
    auto *center = checkbox(tr ? "Pencereleri ilk gösterimde ortala" : "Center windows the first time they appear",
                            options.readEntry("Center", true));
    auto *desktop = checkbox(tr ? "Masaüstüne tıklayınca grubu kenara al" : "Move the group aside on desktop activation",
                             options.readEntry("Desktop", true));
    auto *motion = checkbox(tr ? "Küçültme efekti olarak Uke Stage Geçişleri’ni kullan"
                               : "Use Uke Stage Motion for minimize animations",
                            plugins.readEntry("ukestageflowEnabled", false));
    auto *help = new QLabel(tr ?
        "Sol kenardan bir önizlemeyi içeri sürükleyin veya Shift ile tıklayın. Ayırmak için pencereyi sol kenara taşıyın.\n\n"
        "Meta+Alt+S   Duraklat veya sürdür\nMeta+Alt+Tab   Önceki gruba dön\nMeta+Alt+←   Pencereyi ayır"
        : "Drag a preview in from the left or Shift-click it to join a group. Move a window to the left edge to detach it.\n\n"
          "Meta+Alt+S   Pause or resume\nMeta+Alt+Tab   Previous group\nMeta+Alt+←   Detach window");
    help->setWordWrap(true);
    help->setMinimumWidth(365);
    layout->addWidget(help);
    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Save | QDialogButtonBox::Cancel);
    layout->addWidget(buttons);
    QObject::connect(buttons, &QDialogButtonBox::rejected, &window, &QDialog::reject);
    QObject::connect(buttons, &QDialogButtonBox::accepted, &window, [&] {
        QDBusInterface kwin("org.kde.KWin", "/KWin", "org.kde.KWin");
        if (!kwin.isValid()) {
            QMessageBox::warning(&window, "Uke Stage", tr ? "KWin oturumu bulunamadı." : "No KWin session found.");
            return;
        }
        options.writeEntry("Recent", recent->isChecked(), KConfigBase::Notify);
        options.writeEntry("Single", single->isChecked(), KConfigBase::Notify);
        options.writeEntry("Center", center->isChecked(), KConfigBase::Notify);
        options.writeEntry("Desktop", desktop->isChecked(), KConfigBase::Notify);
        plugins.writeEntry("ukestageEnabled", enabled->isChecked(), KConfigBase::Notify);
        const bool animate = enabled->isChecked() && motion->isChecked();
        if (animate != plugins.readEntry("ukestageflowEnabled", false)) {
            // Restore only the built-in choices changed here.
            auto saved = preferences.group("PreviousEffects");
            for (const auto *key : {"squashEnabled", "magiclampEnabled"}) {
                if (animate) {
                    saved.writeEntry(key, plugins.readEntry(key, QStringLiteral("default")));
                    plugins.writeEntry(key, false, KConfigBase::Notify);
                } else if (saved.hasKey(key)) {
                    const auto old = saved.readEntry(key, QString());
                    if (old == "default") plugins.deleteEntry(key, KConfigBase::Notify);
                    else plugins.writeEntry(key, old, KConfigBase::Notify);
                    saved.deleteEntry(key);
                }
            }
            plugins.writeEntry("ukestageflowEnabled", animate, KConfigBase::Notify);
        }
        if (!preferences.syncNow() || !config.syncNow() ||
            !QDBusConnection::sessionBus().send(QDBusMessage::createMethodCall(
                "org.kde.KWin", "/KWin", "org.kde.KWin", "reconfigure"))) {
            QMessageBox::warning(&window, "Uke Stage", tr ? "Ayarlar uygulanamadı." : "Could not apply settings.");
            return;
        }
        window.accept();
    });
    window.exec();
    return 0;
}
