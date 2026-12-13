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
#include <QFormLayout>
#include <QKeySequence>
#include <QProcess>
#include <QSpinBox>
#include <QTabWidget>
#include <QPainter>
#include <QScrollArea>
#include <QScreen>
// Draw a palette-aware sample without reading windows or capturing the desktop.
class StagePreview final : public QWidget {
public:
    int scale = 100;
    int groups = 6;
    bool flat = true;
    explicit StagePreview(QWidget *parent) : QWidget(parent) {
        setMinimumHeight(145);
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
    }
protected:
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        const qreal h = qMin(height() - 8., (width() - 8.) / 1.78);
        if (h <= 0) return;
        p.translate((width() - h * 1.78) / 2, (height() - h) / 2);
        p.scale(h / 100., h / 100.);
        const auto colors = palette();
        const auto accent = colors.highlight().color();
        p.setPen(QPen(colors.mid().color(), 0.55));
        p.setBrush(colors.alternateBase());
        p.drawRoundedRect(QRectF(0, 0, 178, 100), 3, 3);
        auto pane = [&](QRectF area) {
            p.setPen(QPen(colors.mid().color(), 0.45));
            p.setBrush(colors.base());
            p.drawRoundedRect(area, area.width() * .035, area.width() * .035);
            p.setPen(Qt::NoPen);
            p.setBrush(accent);
            p.drawRect(QRectF(area.x(), area.y(), area.width(), area.height() * .14));
            p.setBrush(colors.mid());
            for (int i = 0; i < 3; ++i)
                p.drawRect(QRectF(area.x() + area.width() * .08, area.y() + area.height() * (.30 + i * .17),
                                  area.width() * (.72 - .12 * i), area.height() * .065));
        };
        pane(QRectF(44, 15, 103, 70));
        const qreal card = 13.35 * scale / 100.;
        const qreal pitch = card * .94;
        const int count = qMin(groups, int(100 / pitch));
        for (int i = 0; i < count; ++i) {
            p.save();
            p.translate(3, 50 + (i - (count - 1) / 2.) * pitch);
            if (!flat) p.rotate(((count - 1) / 2. - i) * 3.8);
            pane(QRectF(0, -card * .31, card * .89, card * .62));
            p.setBrush(accent);
            p.drawEllipse(QPointF(1, card * .28), card * .115, card * .115);
            p.restore();
        }
    }
};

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
    auto checkbox = [](QVBoxLayout *box, const char *key, const QString &label, bool checked) {
        auto *item = new QCheckBox(label);
        item->setObjectName(key);
        item->setChecked(checked);
        box->addWidget(item);
        return item;
    };
    auto *enabled = checkbox(layout, "Enabled", tr ? "Uke Stage’i etkinleştir" : "Enable Uke Stage",
                             plugins.readEntry("ukestageEnabled", false));
    auto font = enabled->font();
    font.setBold(true);
    font.setPointSizeF(font.pointSizeF() + 2);
    enabled->setFont(font);
    auto *tabs = new QTabWidget;
    layout->addWidget(tabs, 1);
    auto page = [&](const QString &label) {
        auto *scroll = new QScrollArea;
        scroll->setFrameShape(QFrame::NoFrame);
        scroll->setWidgetResizable(true);
        auto *panel = new QWidget;
        auto *box = new QVBoxLayout(panel);
        box->setContentsMargins(16, 16, 16, 16);
        box->setSpacing(14);
        scroll->setWidget(panel);
        tabs->addTab(scroll, label);
        return box;
    };
    auto explain = [](QVBoxLayout *box, const QString &text) {
        auto *label = new QLabel(text);
        label->setWordWrap(true);
        box->addWidget(label);
    };
    auto *general = page(tr ? "Pencereler" : "Windows");
    auto *single = checkbox(general, "Single", tr ? "Her uygulamadan tek pencere göster" : "Show one window per application",
                            options.readEntry("Single", false));
    auto *center = checkbox(general, "Center", tr ? "Pencereleri ilk gösterimde ortala" : "Center windows on first display",
                            options.readEntry("Center", true));
    auto *desktop = checkbox(general, "Desktop", tr ? "Masaüstüne tıklayınca grubu kenara al" : "Move groups aside on desktop activation",
                             options.readEntry("Desktop", true));
    auto *motion = checkbox(general, "Motion", tr ? "Uke Stage geçiş efektini kullan" : "Use Uke Stage Motion",
                            plugins.readEntry("ukestageflowEnabled", false));
    auto *timing = new QFormLayout;
    general->addLayout(timing);
    auto spin = [&](QFormLayout *form, const char *key, const QString &label, int lo, int hi,
                    int fallback, int step, const QString &suffix) {
        auto *field = new QSpinBox;
        field->setObjectName(key);
        field->setRange(lo, hi);
        field->setSingleStep(step);
        field->setValue(options.readEntry(key, fallback));
        field->setSuffix(suffix);
        form->addRow(label, field);
        return field;
    };
    auto *speed = spin(timing, "TransitionMs", tr ? "Geçiş süresi" : "Transition duration", 100, 500, 285, 5, " ms");
    speed->setEnabled(motion->isChecked());
    QObject::connect(motion, &QCheckBox::toggled, speed, &QWidget::setEnabled);
    explain(general, tr ?
        "Yan yana açıp gruplamak için önizlemedeki + düğmesine basın. Yerleşimi korumak için sağ tıklayın. Ayırmak için pencereyi sol kenara taşıyın."
        : "Press + on a preview to group windows side by side. Right-click to group without rearranging. Drag a window to the left edge to detach it.");
    general->addStretch();
    auto *strip = page(tr ? "Önizlemeler" : "Previews");
    auto *preview = new StagePreview(&window);
    preview->setAccessibleName(tr ? "Örnek pencere düzeni" : "Example window layout");
    strip->addWidget(preview, 1);
    auto *recent = checkbox(strip, "Recent", tr ? "Son grupları sol kenarda göster" : "Show recent groups on the left",
                            options.readEntry("Recent", true));
    auto *flat = checkbox(strip, "Flat", tr ? "Önizlemeleri ekran kenarına paralel göster" : "Align previews with the screen edge",
                          options.readEntry("Flat", true));
    auto *dimensions = new QFormLayout;
    strip->addLayout(dimensions);
    auto *size = spin(dimensions, "PreviewScale", tr ? "Önizleme boyutu" : "Preview size", 70, 160, 100, 5, tr ? "" : "%");
    if (tr) size->setPrefix("%");
    auto *limit = spin(dimensions, "MaxGroups", tr ? "Görünür grup sınırı" : "Maximum visible groups", 2, 8, 6, 1, "");
    auto redraw = [=] {
        preview->scale = size->value();
        preview->groups = limit->value();
        preview->flat = flat->isChecked();
        preview->update();
    };
    QObject::connect(size, &QSpinBox::valueChanged, preview, redraw);
    QObject::connect(limit, &QSpinBox::valueChanged, preview, redraw);
    QObject::connect(flat, &QCheckBox::toggled, preview, redraw);
    redraw();
    explain(strip, tr ? "Gizli şeridi açmak için imleci sol kenara götürün. Diğer gruplar için şeridi kaydırın."
                      : "Point to the left edge to reveal a hidden strip. Scroll to see more groups.");

    auto *keys = page(tr ? "Kısayollar" : "Shortcuts");
    explain(keys, tr ? "Varsayılan tuş ataması yok. Uke Stage’i etkinleştirip kaydettikten sonra KDE Kısayollar’da “Uke Stage” araması yapın."
                     : "No keys are assigned by default. Enable and save Uke Stage, then search for “Uke Stage” in KDE Shortcuts.");
    auto *actions = new QFormLayout;
    keys->addLayout(actions);
    auto action = [&](const QString &name, const QString &label) {
        auto *value = new QLabel;
        value->setTextFormat(Qt::PlainText);
        value->setWordWrap(true);
        actions->addRow(label, value);
        auto refresh = [=] {
            KConfig shortcuts("kglobalshortcutsrc", KConfig::SimpleConfig);
            const auto saved = shortcuts.group("kwin").readEntry(name, QStringList{}).value(0);
            QStringList display;
            for (const auto &sequence : saved.split('\t', Qt::SkipEmptyParts)) {
                if (sequence != "none")
                    display << QKeySequence::fromString(sequence).toString(QKeySequence::NativeText);
            }
            value->setText(display.isEmpty() ? (tr ? "Atanmamış" : "Unassigned") : display.join(", "));
        };
        QObject::connect(qApp, &QGuiApplication::applicationStateChanged, value, [=](Qt::ApplicationState state) {
            if (state == Qt::ApplicationActive) refresh();
        });
        refresh();
    };
    action("UkeStageToggle", tr ? "Duraklat veya sürdür" : "Pause or resume");
    action("UkeStageNext", tr ? "Önceki grup" : "Previous group");
    action("UkeStageDetach", tr ? "Pencereyi ayır" : "Detach window");
    auto *openKeys = new QPushButton(QIcon::fromTheme("preferences-desktop-keyboard-shortcuts"),
                                     tr ? "KDE Kısayollar’ı aç" : "Open KDE Shortcuts");
    keys->addWidget(openKeys, 0, Qt::AlignLeft);
    QObject::connect(openKeys, &QPushButton::clicked, &window, [&] {
        if (!QProcess::startDetached("kcmshell6", {"kcm_keys"}))
            QMessageBox::warning(&window, "Uke Stage", tr ? "KDE Kısayollar açılamadı." : "Could not open KDE Shortcuts.");
    });
    keys->addStretch();
    window.resize(QSize(490, 505).boundedTo(window.screen()->availableGeometry().size() - QSize(20, 48)));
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
        options.writeEntry("PreviewScale", size->value(), KConfigBase::Notify);
        options.writeEntry("MaxGroups", limit->value(), KConfigBase::Notify);
        options.writeEntry("Flat", flat->isChecked(), KConfigBase::Notify);
        options.writeEntry("TransitionMs", speed->value(), KConfigBase::Notify);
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
