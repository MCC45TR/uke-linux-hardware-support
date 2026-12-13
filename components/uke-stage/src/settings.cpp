// SPDX-License-Identifier: MIT
#include <KCModule>
#include <KPluginFactory>
#include <KCoreConfigSkeleton>
#include <KSharedConfig>
#include <KConfig>
#include <KConfigGroup>
#include <QApplication>
#include <QCheckBox>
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

class StageConfig final : public KCModule {
    Q_OBJECT
    bool single, center, desktop, recent, flat, groupButton, motion;
    qint32 previewScale, maxGroups, transitionMs;
    KSharedConfig::Ptr kwin = KSharedConfig::openConfig("kwinrc");
    KSharedConfig::Ptr preferences = KSharedConfig::openConfig("ukestagerc");

public:
    StageConfig(QObject *parent, const KPluginMetaData &data) : KCModule(parent, data) {
        const bool tr = QLocale().language() == QLocale::Turkish;
        auto &window = *widget();
        window.setMinimumSize(390, 350);
        auto *layout = new QVBoxLayout(&window);
        layout->setContentsMargins(0, 0, 0, 0);
        auto *settings = new KCoreConfigSkeleton(preferences, this);
        settings->setCurrentGroup("Stage");
        settings->addItemBool("Single", single, false);
        settings->addItemBool("Center", center, true);
        settings->addItemBool("Desktop", desktop, true);
        settings->addItemBool("Recent", recent, true);
        settings->addItemBool("Flat", flat, true);
        settings->addItemBool("GroupButton", groupButton, true);
        settings->addItemInt("PreviewScale", previewScale, 100);
        settings->addItemInt("MaxGroups", maxGroups, 6);
        settings->addItemInt("TransitionMs", transitionMs, 285);
        for (auto *item : settings->items()) item->setWriteFlags(KConfigBase::Notify);
        auto checkbox = [](QVBoxLayout *box, const char *key, const QString &label) {
            auto *item = new QCheckBox(label);
            item->setObjectName(QStringLiteral("kcfg_") + key);
            box->addWidget(item);
        };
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
        checkbox(general, "Single", tr ? "Her uygulamadan tek pencere göster" : "Show one window per application");
        checkbox(general, "Center", tr ? "Pencereleri ilk gösterimde ortala" : "Center windows on first display");
        checkbox(general, "Desktop", tr ? "Masaüstüne tıklayınca grubu kenara al" : "Move groups aside on desktop activation");
        checkbox(general, "GroupButton", tr ? "Grubu kenara alma düğmesini göster" : "Show a button to move the group aside");
        auto *animation = new QWidget;
        auto *animationLayout = new QVBoxLayout(animation);
        animationLayout->setContentsMargins(0, 0, 0, 0);
        checkbox(animationLayout, "Motion", tr ? "Küçültme animasyonu olarak Uke Stage Geçişleri’ni kullan" :
                                                "Use Uke Stage Motion as the minimize animation");
        general->addWidget(animation);
        auto *effects = new KCoreConfigSkeleton(kwin, this);
        effects->setCurrentGroup("Plugins");
        effects->addItemBool("Motion", motion, false, "ukestageflowEnabled")->setWriteFlags(KConfigBase::Notify);
        auto *timing = new QFormLayout;
        general->addLayout(timing);
        auto spin = [&](QFormLayout *form, const char *key, const QString &label, int lo, int hi,
                        int step, const QString &suffix) {
            auto *field = new QSpinBox;
            field->setObjectName(QStringLiteral("kcfg_") + key);
            field->setRange(lo, hi);
            field->setSingleStep(step);

            field->setSuffix(suffix);
            form->addRow(label, field);
            return field;
        };
        spin(timing, "TransitionMs", tr ? "Geçiş süresi" : "Transition duration", 100, 500, 5, " ms");
        explain(general, tr ?
            "Yan yana açıp gruplamak için önizlemedeki + düğmesine basın. Yerleşimi korumak için sağ tıklayın. Ayırmak için pencereyi sol kenara taşıyın."
            : "Press + on a preview to group windows side by side. Right-click to group without rearranging. Drag a window to the left edge to detach it.");
        general->addStretch();
        auto *strip = page(tr ? "Önizlemeler" : "Previews");
        auto *preview = new StagePreview(&window);
        preview->setAccessibleName(tr ? "Örnek pencere düzeni" : "Example window layout");
        strip->addWidget(preview, 1);
        checkbox(strip, "Recent", tr ? "Son grupları sol kenarda göster" : "Show recent groups on the left");
        checkbox(strip, "Flat", tr ? "Önizlemeleri ekran kenarına paralel göster" : "Align previews with the screen edge");
        auto *dimensions = new QFormLayout;
        strip->addLayout(dimensions);
        auto *size = spin(dimensions, "PreviewScale", tr ? "Önizleme boyutu" : "Preview size", 70, 160, 5, tr ? "" : "%");
        if (tr) size->setPrefix("%");
        auto *limit = spin(dimensions, "MaxGroups", tr ? "Görünür grup sınırı" : "Maximum visible groups", 2, 8, 1, "");
        auto *flat = window.findChild<QCheckBox *>("kcfg_Flat");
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
        QObject::connect(openKeys, &QPushButton::clicked, &window, [tr, &window] {
            if (!QProcess::startDetached("kcmshell6", {"kcm_keys"}))
                QMessageBox::warning(&window, "Uke Stage", tr ? "KDE Kısayollar açılamadı." : "Could not open KDE Shortcuts.");
        });
        keys->addStretch();
        addConfig(settings, widget());
        addConfig(effects, animation);
    }

    void save() override {
        auto plugins = kwin->group("Plugins");
        const bool animate = widget()->findChild<QCheckBox *>("kcfg_Motion")->isChecked();
        if (animate != plugins.readEntry("ukestageflowEnabled", false)) {
            auto saved = preferences->group("PreviousEffects");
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
        }
        KCModule::save();
        preferences->syncNow();
        kwin->syncNow();
    }
};
K_PLUGIN_CLASS_WITH_JSON(StageConfig, "settings.json")
#include "settings.moc"
