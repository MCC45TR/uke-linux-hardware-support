// SPDX-License-Identifier: MIT
#include "configsync.h"
#include <KCModule>
#include <KPluginFactory>
#include <KCoreConfigSkeleton>
#include <KSharedConfig>
#include <KConfig>
#include <KConfigGroup>
#include <QApplication>
#include <QCheckBox>
#include <QComboBox>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusVariant>
#include <QScreen>
#include <QSignalBlocker>
#include <QLabel>
#include <QMessageBox>
#include <QPushButton>
#include <QVBoxLayout>
#include <QFormLayout>
#include <QKeySequence>
#include <QProcess>
#include <QSpinBox>
#include <QSlider>
#include <QRadioButton>
#include <QMouseEvent>
#include <QStyleOptionSlider>
#include <QTabWidget>
#include <QPainter>
#include <QPainterPath>
#include <QScrollArea>
#include <QtMath>
// A tap on the groove selects the closest stop, just like dragging the thumb.
class StepSlider final : public QSlider {
public:
    StepSlider() : QSlider(Qt::Horizontal) {
        setRange(1, 10);
        setPageStep(1);
        setTickInterval(1);
        setTickPosition(QSlider::TicksBelow);
        setMinimumHeight(44);
    }
protected:
    void seek(QMouseEvent *event) {
        QStyleOptionSlider option;
        initStyleOption(&option);
        const int handle = style()->pixelMetric(QStyle::PM_SliderLength, &option, this);
        setValue(QStyle::sliderValueFromPosition(minimum(), maximum(),
            qRound(event->position().x()) - handle / 2, qMax(1, width() - handle), option.upsideDown));
        event->accept();
    }
    void mousePressEvent(QMouseEvent *event) override {
        if (event->button() != Qt::LeftButton) return event->ignore();
        setSliderDown(true);
        seek(event);
    }
    void mouseMoveEvent(QMouseEvent *event) override {
        if (isSliderDown()) seek(event);
    }
    void mouseReleaseEvent(QMouseEvent *event) override {
        if (isSliderDown() && event->button() == Qt::LeftButton) {
            seek(event);
            setSliderDown(false);
        }
    }
};

// Preserve the percentage key used by existing installations.
class PreviewSize final : public QWidget {
    Q_OBJECT
    Q_PROPERTY(int percent READ percent WRITE setPercent NOTIFY percentChanged USER true)
    StepSlider *slider = new StepSlider;
public:
    explicit PreviewSize(bool turkish) {
        setObjectName("kcfg_PreviewScale");
        auto *row = new QHBoxLayout(this);
        row->setContentsMargins(0, 0, 0, 0);
        auto *less = new QPushButton(QStringLiteral("−"));
        auto *more = new QPushButton(QStringLiteral("+"));
        auto *value = new QLabel;
        value->setMinimumWidth(value->fontMetrics().horizontalAdvance("10 / 10  ·  %160"));
        less->setAccessibleName(turkish ? "Küçült" : "Smaller");
        more->setAccessibleName(turkish ? "Büyüt" : "Larger");
        for (auto *button : {less, more}) button->setFixedSize(44, 44);
        slider->setAccessibleName(turkish ? "Önizleme boyutu" : "Preview size");
        slider->setObjectName("SizeSteps");
        row->addWidget(less);
        row->addWidget(slider, 1);
        row->addWidget(more);
        row->addWidget(value);
        setFocusProxy(slider);
        connect(less, &QPushButton::clicked, slider, [this] { slider->triggerAction(QSlider::SliderSingleStepSub); });
        connect(more, &QPushButton::clicked, slider, [this] { slider->triggerAction(QSlider::SliderSingleStepAdd); });
        connect(slider, &QSlider::valueChanged, this, [=, this](int step) {
            less->setEnabled(step > 1);
            more->setEnabled(step < 10);
            const auto number = QString::number(percent());
            value->setText(QString::number(step) + " / 10  ·  " + (turkish ? "%" + number : number + "%"));
            Q_EMIT percentChanged();
        });
        setPercent(100);
    }
    int percent() const { return 60 + 10 * slider->value(); }
    void setPercent(int value) { slider->setValue(qRound(qBound(70, value, 160) / 10.0) - 6); }
Q_SIGNALS:
    void percentChanged();
};

class PreviewAngle final : public QWidget {
    Q_OBJECT
    Q_PROPERTY(bool flat READ flat WRITE setFlat NOTIFY angleChanged USER true)
    QRadioButton *parallel = new QRadioButton;
    QRadioButton *tilted = new QRadioButton;
public:
    explicit PreviewAngle(bool turkish) {
        setObjectName("kcfg_Flat");
        parallel->setObjectName("Parallel");
        parallel->setText(turkish ? "Paralel" : "Parallel");
        tilted->setText(turkish ? "Sabit açılı" : "Fixed angle");
        auto *row = new QHBoxLayout(this);
        row->setContentsMargins(0, 0, 0, 0);
        for (auto *radio : {parallel, tilted}) {
            radio->setMinimumHeight(44);
            row->addWidget(radio);
        }
        setFlat(false);
        connect(parallel, &QRadioButton::toggled, this, &PreviewAngle::angleChanged);
    }
    bool flat() const { return parallel->isChecked(); }
    void setFlat(bool value) { (value ? parallel : tilted)->setChecked(true); }
Q_SIGNALS:
    void angleChanged();
};

// Draw a palette-aware sample without reading windows or capturing the desktop.
class StagePreview final : public QWidget {
public:
    int edge = 0;
    int alignment = 1;
    bool icons = true;
    int scale = 100;
    int groups = 6;
    int spacing = 8;
    int cornerRadius = 0;
    int angle = 32;
    bool flat = false;
    bool sharedTilt = true;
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
        auto pane = [&](QRectF area, qreal radius) {
            p.save();
            QPainterPath frame;
            frame.addRoundedRect(area, radius, radius);
            p.setPen(QPen(colors.mid().color(), 0.45));
            p.setBrush(colors.base());
            p.drawPath(frame);
            p.setClipPath(frame, Qt::IntersectClip);
            p.setPen(Qt::NoPen);
            p.setBrush(accent);
            p.drawRect(QRectF(area.x(), area.y(), area.width(), area.height() * .14));
            p.setBrush(colors.mid());
            for (int i = 0; i < 3; ++i)
                p.drawRect(QRectF(area.x() + area.width() * .08, area.y() + area.height() * (.30 + i * .17),
                                  area.width() * (.72 - .12 * i), area.height() * .065));
            p.restore();
        };
        pane(QRectF(44, 15, 103, 70), 3.6);
        const qreal card = 13.35 * scale / 100.;
        const qreal pitch = qMax(9., card * .88) + spacing / 10.;
        const int count = qMin(groups, int((edge < 2 ? 100 : 170) / (edge < 2 ? pitch : pitch + card * .2)));
        QTransform tilt;
        tilt.rotate((edge == 1 || edge == 2) ? -angle : angle, edge < 2 ? Qt::YAxis : Qt::XAxis, card * 8);
        const qreal step = edge < 2 ? pitch : pitch + card * .2;
        const qreal room = edge < 2 ? 100 : 178;
        const qreal middle = (room - count * step) * alignment / 2. + count * step / 2.;
        if (!flat && sharedTilt) {
            const auto radians = qDegreesToRadians(qreal(angle));
            const auto cosine = qCos(radians);
            const auto depth = (edge == 1 || edge == 3 ? -1 : 1) * qSin(radians) / ((edge < 2 ? 178 : 100) * .42);
            const QTransform plane = edge < 2 ? QTransform(cosine, 0, depth, 0, 1, 0, 0, 0, 1) :
                                                QTransform(1, 0, 0, 0, cosine, depth, 0, 0, 1);
            const QPointF pivot(edge < 2 ? (edge == 0 ? 0 : 178) : 89,
                                edge < 2 ? 50 : (edge == 2 ? 0 : 100));
            p.translate(pivot);
            p.setTransform(plane, true);
            p.translate(-pivot);
        }
        for (int i = 0; i < count; ++i) {
            p.save();
            const auto delta = i - (count - 1) / 2.;
            if (edge < 2) p.translate(edge == 0 ? 3 : 175 - card * .89, middle + delta * step);
            else p.translate(middle - card * .445 + delta * step, edge == 2 ? 9 : 91);
            if (!flat && !sharedTilt) p.setTransform(tilt, true);
            pane(QRectF(0, -card * .31, card * .89, card * .62), cornerRadius / 8.0);
            p.setBrush(accent);
            if (icons) p.drawEllipse(QPointF(1, card * .28), card * .115, card * .115);
            p.restore();
        }
    }
};

// Persist connector names, never the transient index in the screen list.
class DisplayChoice final : public QWidget {
    Q_OBJECT
    Q_PROPERTY(QString selection READ selection WRITE setSelection NOTIFY selectionChanged USER true)
    QComboBox *box = new QComboBox;
    bool isTurkish;
public:
    explicit DisplayChoice(bool turkish) : isTurkish(turkish) {
        setObjectName("kcfg_Display");
        auto *layout = new QHBoxLayout(this);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->addWidget(box);
        setFocusProxy(box);
        box->setObjectName("DisplayChoice");
        box->setAccessibleName(isTurkish ? "Ekran" : "Display");
        box->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
        box->setMinimumContentsLength(15);
        setSelection("all");
        connect(box, &QComboBox::currentIndexChanged, this, &DisplayChoice::selectionChanged);
        auto refresh = [this] { setSelection(selection()); };
        connect(qApp, &QGuiApplication::screenAdded, this, refresh);
        connect(qApp, &QGuiApplication::screenRemoved, this, refresh);
    }
    QString selection() const { return box->currentData().toString(); }
    void setSelection(const QString &value) {
        QSignalBlocker block(box);
        box->clear();
        box->addItem(isTurkish ? "Tüm ekranlar" : "All displays", "all");
        box->addItem(isTurkish ? "Birincil ekran (dinamik)" : "Primary display (dynamic)", "primary");
        for (auto *screen : QGuiApplication::screens()) {
            const auto name = screen->name();
            if (!name.isEmpty()) box->addItem(name + (screen->model().isEmpty() ? "" : " · " + screen->model()), name);
        }
        if (!value.isEmpty() && box->findData(value) < 0)
            box->addItem(value + (isTurkish ? " (bağlı değil)" : " (disconnected)"), value);
        box->setCurrentIndex(qMax(0, box->findData(value)));
    }
Q_SIGNALS:
    void selectionChanged();
};

class StageConfig final : public KCModule {
    Q_OBJECT
    QString display;
    bool limitDesktops, limitActivities, openTextDrops;
    bool showIcons, single, center, desktop, recent, flat, sharedTilt, groupButton, motion, touchEdge, rememberOrder, tileOnAdd;
    bool showAddButton, centerAddButton, keyboardNavigation, followPlasmaMotion, separateOnStart;
    bool returnToDisplay;
    qint32 edge, edgeAlignment, previewScale, maxGroups, transitionMs, motionCurve, spacing, cornerRadiusStep, tilt;
    KSharedConfig::Ptr kwin = KSharedConfig::openConfig("kwinrc");
    KSharedConfig::Ptr preferences = KSharedConfig::openConfig("ukestagerc");

    void showVersion(QLabel *label, bool tr) {
        const auto installed = QStringLiteral(KSTAGE_VERSION);
        const auto heading = (tr ? QStringLiteral("Kurulu KStage %1") : QStringLiteral("Installed KStage %1")).arg(installed);
        label->setText(heading);
        const auto bus = QDBusConnection::sessionBus();
        auto effect = QDBusMessage::createMethodCall("org.kde.KWin", "/Effects", "org.kde.kwin.Effects", "isEffectLoaded");
        effect << QStringLiteral("ukestage");
        auto *check = new QDBusPendingCallWatcher(bus.asyncCall(effect, 1200), label);
        connect(check, &QDBusPendingCallWatcher::finished, label,
                [label, heading, installed, tr, bus](QDBusPendingCallWatcher *result) {
            const QDBusPendingReply<bool> loaded = *result;
            result->deleteLater();
            if (loaded.isError()) return;
            if (!loaded.value()) {
                label->setText(heading + (tr ? " · Efekt kapalı" : " · Effect disabled"));
                return;
            }
            auto version = QDBusMessage::createMethodCall("org.kde.KWin", "/KStage", "org.freedesktop.DBus.Properties", "Get");
            version << QStringLiteral("org.uke.KStage1") << QStringLiteral("LoadedVersion");
            auto *query = new QDBusPendingCallWatcher(bus.asyncCall(version, 1200), label);
            connect(query, &QDBusPendingCallWatcher::finished, label,
                    [label, heading, installed, tr](QDBusPendingCallWatcher *result) {
                const QDBusPendingReply<QDBusVariant> reply = *result;
                result->deleteLater();
                const auto loaded = reply.isError() ? QString() : reply.value().variant().toString();
                const auto session = loaded.isEmpty() ? (tr ? QStringLiteral(" · Eski KStage oturumu") : QStringLiteral(" · Older KStage session"))
                    : (tr ? QStringLiteral(" · Oturumda %1") : QStringLiteral(" · Session %1")).arg(loaded);
                label->setText(heading + session + (loaded == installed ? QString() :
                    (tr ? "\nYeni sürüm için Plasma oturumunu yeniden açın." : "\nStart a new Plasma session to load the installed version.")));
            });
        });
    }

public:
    StageConfig(QObject *parent, const KPluginMetaData &data) : KCModule(parent, data) {
        const bool tr = QLocale().language() == QLocale::Turkish;
        auto &window = *widget();
        window.setMinimumSize(390, 350);
        auto *layout = new QVBoxLayout(&window);
        layout->setContentsMargins(0, 0, 0, 0);
        auto *settings = new KCoreConfigSkeleton(preferences, this);
        settings->setCurrentGroup("Stage");
        settings->addItemBool("ShowIcons", showIcons, true);
        settings->addItemBool("LimitDesktops", limitDesktops, true);
        settings->addItemBool("LimitActivities", limitActivities, true);
        settings->addItemBool("OpenTextDrops", openTextDrops, false);
        settings->addItemBool("ReturnToDisplay", returnToDisplay, true);
        settings->addItemBool("KeyboardNavigation", keyboardNavigation, true);
        settings->addItemBool("FollowPlasmaMotion", followPlasmaMotion, true);
        settings->addItemBool("SeparateOnStart", separateOnStart, true);
        settings->addItemInt("Edge", edge, 0);
        settings->addItemInt("EdgeAlignment", edgeAlignment, 1);
        settings->addItemString("Display", display, "all");
        settings->addItemBool("Single", single, false);
        settings->addItemBool("Center", center, true);
        settings->addItemBool("Desktop", desktop, true);
        settings->addItemBool("Recent", recent, true);
        settings->addItemBool("Flat", flat, false);
        settings->addItemBool("SharedTilt", sharedTilt, true);
        settings->addItemBool("GroupButton", groupButton, true);
        settings->addItemBool("TileOnAdd", tileOnAdd, true);
        settings->addItemBool("ShowAddButton", showAddButton, true);
        settings->addItemBool("CenterAddButton", centerAddButton, false);
        settings->addItemBool("TouchEdge", touchEdge, true);
        settings->addItemBool("RememberOrder", rememberOrder, true);
        settings->addItemInt("PreviewScale", previewScale, 100);
        settings->addItemInt("MaxGroups", maxGroups, 6);
        settings->addItemInt("TransitionMs", transitionMs, 285);
        settings->addItemInt("MotionCurve", motionCurve, 0);
        settings->addItemInt("Spacing", spacing, 8);
        settings->addItemInt("CornerRadiusStep", cornerRadiusStep, 0);
        settings->addItemInt("Tilt", tilt, 32);
        for (auto *item : settings->items()) item->setWriteFlags(KConfigBase::Notify);
        auto checkbox = [](QVBoxLayout *box, const char *key, const QString &label) {
            auto *item = new QCheckBox(label);
            item->setObjectName(QStringLiteral("kcfg_") + key);
            box->addWidget(item);
            return item;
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
        checkbox(general, "SeparateOnStart", tr ? "Açık pencereleri ayrı Stage’lerle başlat" : "Start open windows in separate Stages");
        checkbox(general, "Single", tr ? "Her uygulamadan tek pencere göster" : "Show one window per application");
        checkbox(general, "Center", tr ? "Pencereleri ilk gösterimde ortala" : "Center windows on first display");
        checkbox(general, "Desktop", tr ? "Masaüstüne tıklayınca grubu kenara al" : "Move groups aside on desktop activation");
        checkbox(general, "GroupButton", tr ? "Grubu kenara alma düğmesini göster" : "Show a button to move the group aside");
        checkbox(general, "TileOnAdd", tr ? "Gruba eklerken pencereleri otomatik döşe" :
                                             "Tile windows automatically when adding to a group");
        checkbox(general, "TouchEdge", tr ? "Seçilen kenardan içeri kaydırınca şeridi aç" : "Swipe from the selected edge to reveal the strip");
        auto *animation = new QWidget;
        auto *animationLayout = new QVBoxLayout(animation);
        animationLayout->setContentsMargins(0, 0, 0, 0);
        auto *motionBox = new QCheckBox(tr ? "Küçültme animasyonu olarak KStage Geçişleri’ni kullan" :
                                            "Use KStage Motion as the minimize animation");
        animationLayout->addWidget(motionBox);
        general->addWidget(animation);
        auto *effects = new KCoreConfigSkeleton(kwin, this);
        effects->setCurrentGroup("Plugins");
        effects->addItemBool("Motion", motion, false, "ukestageflowEnabled")->setWriteFlags(KConfigBase::Notify);
        checkbox(general, "FollowPlasmaMotion", tr ? "Plasma’nın animasyon hızını izle" : "Follow Plasma’s animation speed");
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
        const auto speedLabel = tr ? "Animasyon hızı" : "Animation speed";
        auto *speed = new StepSlider;
        speed->setObjectName("AnimationSpeed");
        speed->setAccessibleName(speedLabel);
        constexpr int speedStepMs = 50;
        speed->setRange(0, 8);
        auto *speedRow = new QHBoxLayout;
        speedRow->addWidget(new QLabel(tr ? "Yavaş" : "Slow"));
        speedRow->addWidget(speed, 1);
        speedRow->addWidget(new QLabel(tr ? "Hızlı" : "Fast"));
        timing->setRowWrapPolicy(QFormLayout::WrapLongRows);
        timing->addRow(speedLabel, speedRow);
        auto *duration = spin(timing, "TransitionMs", tr ? "Geçiş süresi" : "Transition duration", 100, 500, 5, " ms");
        // Point to the nearest stop without rewriting an existing exact duration.
        auto syncSpeed = [=](int ms) {
            const QSignalBlocker blocked(speed);
            speed->setValue(qRound((duration->maximum() - ms) / qreal(speedStepMs)));
            speed->setAccessibleDescription(duration->text());
        };
        connect(duration, &QSpinBox::valueChanged, speed, syncSpeed);
        auto selectSpeed = [=] { duration->setValue(duration->maximum() - speed->value() * speedStepMs); };
        connect(speed, &QSlider::valueChanged, duration, selectSpeed);
        connect(speed, &QSlider::sliderReleased, duration, selectSpeed);
        syncSpeed(duration->value());
        auto *curve = new QComboBox;
        curve->setObjectName("kcfg_MotionCurve");
        curve->addItems(tr ? QStringList{"Yumuşak (Sinüs)", "Yumuşak (Kübik)", "Yumuşak (Kuadratik)", "Hızlı başlayıp yavaşla"}
                           : QStringList{"Ease in-out (Sine)", "Ease in-out (Cubic)", "Ease in-out (Quadratic)", "Ease out (Cubic)"});
        timing->addRow(tr ? "Animasyon eğrisi" : "Animation curve", curve);
        explain(general, tr ?
            "Yan yana açmak için + düğmesine basın veya pencereyi ya da önizlemesini başka bir kartın üzerinde kısa süre tutun. Gruptan çıkarmak için Ayır’a bırakın. Ekran kenarı Plasma’nın yaslama işlevini korur."
            : "Press + or hold a window or preview over another card to group side by side. Drop onto Detach to remove one window. The screen edge still tiles windows.");
        general->addStretch();
        auto *strip = page(tr ? "Önizlemeler" : "Previews");
        auto *preview = new StagePreview(&window);
        preview->setAccessibleName(tr ? "Örnek pencere düzeni" : "Example window layout");
        strip->addWidget(preview, 1);
        auto *location = page(tr ? "Konum" : "Placement");
        auto *version = new QLabel;
        version->setObjectName("KStageVersionStatus");
        version->setTextFormat(Qt::PlainText);
        version->setWordWrap(true);
        location->addWidget(version);
        showVersion(version, tr);
        auto *placement = new QFormLayout;
        placement->setRowWrapPolicy(QFormLayout::WrapLongRows);
        location->addLayout(placement);
        auto *edgeBox = new QComboBox;
        edgeBox->setObjectName("kcfg_Edge");
        edgeBox->addItems(tr ? QStringList{"Sol", "Sağ", "Üst", "Alt"} : QStringList{"Left", "Right", "Top", "Bottom"});
        placement->addRow(tr ? "Kenar" : "Edge", edgeBox);
        auto *alignmentBox = new QComboBox;
        alignmentBox->setObjectName("kcfg_EdgeAlignment");
        alignmentBox->addItems(QStringList(3, QString()));
        auto updateAlignmentLabels = [=] {
            const bool vertical = edgeBox->currentIndex() < 2;
            alignmentBox->setItemText(0, vertical ? (tr ? "Üst" : "Top") : (tr ? "Sol" : "Left"));
            alignmentBox->setItemText(1, tr ? "Orta" : "Center");
            alignmentBox->setItemText(2, vertical ? (tr ? "Alt" : "Bottom") : (tr ? "Sağ" : "Right"));
        };
        connect(edgeBox, &QComboBox::currentIndexChanged, alignmentBox, updateAlignmentLabels);
        updateAlignmentLabels();
        placement->addRow(tr ? "Kenar hizası" : "Alignment along edge", alignmentBox);
        auto *addButton = checkbox(location, "ShowAddButton", tr ? "+ düğmesini göster" : "Show the + button");
        auto *centerAdd = checkbox(location, "CenterAddButton", tr ? "+ düğmesini sağ ortaya yerleştir" : "Center the + button on the right");
        connect(addButton, &QCheckBox::toggled, centerAdd, &QCheckBox::setEnabled);
        centerAdd->setEnabled(addButton->isChecked());
        placement->addRow(tr ? "Ekran" : "Display", new DisplayChoice(tr));
        checkbox(location, "ReturnToDisplay", tr ? "Ekran yeniden bağlandığında Stage’leri geri taşı" :
                                                  "Return Stages to a reconnected display");
        checkbox(location, "ShowIcons", tr ? "Pencere simgelerini göster" : "Show window icons");
        checkbox(location, "Recent", tr ? "Son grupları seçilen kenarda göster" : "Show recent groups at the selected edge");
        explain(location, tr ? "Birincil ekran seçimi Plasma ayarlarını izler. Seçtiğiniz ekran bağlı değilse şerit geçici olarak birincil ekranda gösterilir. Diğer ekranlardaki pencereler olduğu gibi kalır."
                             : "Primary display follows Plasma settings. If the selected display is disconnected, the strip temporarily uses the primary display. Windows on other displays are left alone.");
        checkbox(location, "LimitDesktops", tr ? "Yalnızca geçerli sanal masaüstünü göster" : "Show only the current virtual desktop");
        checkbox(location, "LimitActivities", tr ? "Yalnızca geçerli Plasma etkinliğini göster" : "Show only the current Plasma activity");
        location->addStretch();
        auto *drops = page(tr ? "Sürükle ve bırak" : "Drag and drop");
        checkbox(drops, "OpenTextDrops", tr ? "Bırakılan .txt dosyalarını varsayılan uygulamayla aç" :
                                            "Open dropped .txt files in the default application");
        explain(drops, tr ? "Panelden bir uygulamayı Stage kartına sürükleyerek gruba ekleyin. Dosyaları aktarmak için kartın üzerinde kısa süre bekleyin ve açılan pencereye bırakın."
                           : "Drag an application from the panel onto a Stage card to add it. For files, hold over a card briefly and drop onto the window that opens.");
        drops->addStretch();
        checkbox(strip, "RememberOrder", tr ? "Kart sırasını sonraki oturumlarda hatırla" : "Remember card order across sessions");
        auto *angles = new PreviewAngle(tr);
        strip->addWidget(angles);
        auto *shared = checkbox(strip, "SharedTilt", tr ? "Kartları birlikte eğ" : "Tilt cards together");
        shared->setToolTip(tr ? "Kartlar ekran kenarına hizalı tek düzlemde eğilir. Yalnızca işaret edilen kart öne çıkar."
                              : "Cards share a plane aligned with the display edge. Only the pointed-at card comes forward.");
        auto *size = new PreviewSize(tr);
        strip->addWidget(size);
        auto *dimensions = new QFormLayout;
        strip->addLayout(dimensions);
        auto slider = [&](const char *key, const QString &label, int min, int max, const QString &unit, int increment = 1) {
            auto *row = new QHBoxLayout;
            auto *field = new StepSlider;
            field->setObjectName(QStringLiteral("kcfg_") + key);
            field->setAccessibleName(label);
            field->setRange(min, max);
            field->setTickPosition(QSlider::NoTicks);
            auto *readout = new QLabel;
            readout->setMinimumWidth(readout->fontMetrics().horizontalAdvance("64 px"));
            auto update = [=](int n) { readout->setText(QString::number(n * increment) + unit); };
            connect(field, &QSlider::valueChanged, readout, update);
            update(field->value());
            row->addWidget(field, 1);
            row->addWidget(readout);
            dimensions->addRow(label, row);
            return field;
        };
        auto *gap = slider("Spacing", tr ? "Kart aralığı" : "Card spacing", 0, 64, " px");
        auto *corners = slider("CornerRadiusStep", tr ? "Önizleme köşe yuvarlaklığı" : "Preview corner radius",
                               0, 6, " px", 2);
        corners->setTickPosition(QSlider::TicksBelow);
        corners->setTickInterval(1);
        auto *angle = slider("Tilt", tr ? "Eğim açısı" : "Tilt angle", 5, 60, "°");
        auto *limit = spin(dimensions, "MaxGroups", tr ? "Görünür grup sınırı" : "Maximum visible groups", 2, 8, 1, "");
        auto *iconBox = window.findChild<QCheckBox *>("kcfg_ShowIcons");
        auto redraw = [=] {
            preview->edge = edgeBox->currentIndex();
            preview->alignment = alignmentBox->currentIndex();
            preview->icons = iconBox->isChecked();
            preview->scale = size->percent();
            preview->groups = limit->value();
            preview->flat = angles->flat();
            preview->sharedTilt = shared->isChecked();
            preview->spacing = gap->value();
            preview->cornerRadius = corners->value() * 2;
            preview->angle = angle->value();
            angle->setEnabled(!angles->flat());
            shared->setEnabled(!angles->flat());
            preview->update();
        };
        QObject::connect(edgeBox, &QComboBox::currentIndexChanged, preview, redraw);
        QObject::connect(alignmentBox, &QComboBox::currentIndexChanged, preview, redraw);
        QObject::connect(iconBox, &QCheckBox::toggled, preview, redraw);
        QObject::connect(size, &PreviewSize::percentChanged, preview, redraw);
        QObject::connect(gap, &QSlider::valueChanged, preview, redraw);
        QObject::connect(corners, &QSlider::valueChanged, preview, redraw);
        QObject::connect(angle, &QSlider::valueChanged, preview, redraw);
        QObject::connect(limit, &QSpinBox::valueChanged, preview, redraw);
        QObject::connect(angles, &PreviewAngle::angleChanged, preview, redraw);
        QObject::connect(shared, &QCheckBox::toggled, preview, redraw);
        redraw();
        explain(strip, tr ? "Kartları kaydırın veya fare tekerini kullanın. Sıralamak için basılı tutup sürükleyin. Menü için uzun basın ya da sağ tıklayın."
                          : "Swipe or scroll for more cards. Hold and drag to reorder. Long press or right-click for actions.");

        auto *keys = page(tr ? "Kısayollar" : "Shortcuts");
        explain(keys, tr ? "Varsayılan tuş ataması yok. KStage’i etkinleştirip kaydettikten sonra KDE Kısayollar’da “KStage” araması yapın."
                         : "No keys are assigned by default. Enable and save KStage, then search for “KStage” in KDE Shortcuts.");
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
        action("UkeStageOverview", tr ? "Tüm Stage’ler" : "All Stages");
        action("UkeStagePin", tr ? "Pencereyi Stage’ler arasında görünür tut" : "Keep window visible across Stages");
        action("UkeStageWindowNext", tr ? "Stage’deki sonraki pencere" : "Next window in Stage");
        action("UkeStageWindowPrevious", tr ? "Stage’deki önceki pencere" : "Previous window in Stage");
        checkbox(keys, "KeyboardNavigation", tr ? "Stage genel bakışında klavyeyle gezin" : "Use keyboard navigation in the Stage overview");
        auto *openKeys = new QPushButton(QIcon::fromTheme("preferences-desktop-keyboard-shortcuts"),
                                         tr ? "KDE Kısayollar’ı aç" : "Open KDE Shortcuts");
        keys->addWidget(openKeys, 0, Qt::AlignLeft);
        QObject::connect(openKeys, &QPushButton::clicked, &window, [tr, &window] {
            if (!QProcess::startDetached("kcmshell6", {"kcm_keys"}))
                QMessageBox::warning(&window, "KStage", tr ? "KDE Kısayollar açılamadı." : "Could not open KDE Shortcuts.");
        });
        keys->addStretch();
        addConfig(settings, widget());
        motionBox->setObjectName("kcfg_Motion");
        addConfig(effects, animation);
    }

    void save() override {
        if (!widget()->findChild<QCheckBox *>("kcfg_RememberOrder")->isChecked() &&
            preferences->group("Stage").readEntry("RememberOrder", true))
            preferences->deleteGroup("CardOrder", KConfigBase::Notify);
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
        syncStageConfig(*preferences);
        syncStageConfig(*kwin);
    }
};
K_PLUGIN_CLASS_WITH_JSON(StageConfig, "settings.json")
#include "settings.moc"
