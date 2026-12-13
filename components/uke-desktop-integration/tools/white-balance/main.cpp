// SPDX-License-Identifier: MIT
#include "profile.hpp"
#include "display.hpp"

#include <QApplication>
#include <QComboBox>
#include <QDBusInterface>
#include <QDBusReply>
#include <QDeadlineTimer>
#include <QDir>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QGridLayout>
#include <QLabel>
#include <QLocale>
#include <QLockFile>
#include <QPainter>
#include <QProcess>
#include <QProcessEnvironment>
#include <QPointer>
#include <QPushButton>
#include <QRegularExpression>
#include <QScreen>
#include <QShortcut>
#include <QSignalBlocker>
#include <QSlider>
#include <QSpinBox>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QThread>
#include <QTimer>
#include <QVBoxLayout>
#include <QWindow>

#include <algorithm>
#include <cstdlib>
#include <memory>

namespace white_balance {

QString local(const char *en, const char *tr)
{
    return QString::fromUtf8(QLocale().language() == QLocale::Turkish ? tr : en);
}

QByteArray readField(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return {};
    return file.read(4096);
}

bool supportedPanel()
{
    const QString dt = QStringLiteral("/sys/firmware/devicetree/base");
    const auto board = readField(dt + "/compatible").split(0);
    const auto panel = readField(dt + "/soc/display-subsystem@ae00000/dsi@ae94000/panel@0/compatible").split(0);
    const auto preset = readField(QStringLiteral("/sys/module/msm/parameters/o82_color_profile"));
    return board.contains("xiaomi,uke") && board.contains("qcom,sm7675") &&
           (panel.contains("xiaomi,o82-36-02-0a") || panel.contains("xiaomi,o82-42-02-0b")) &&
           !preset.isEmpty() && (preset.trimmed().isEmpty() || preset.trimmed() == "(null)");
}

std::pair<bool, QString> kscreen(const QStringList &args, int timeout)
{
    QProcess process;
    auto env = QProcessEnvironment::systemEnvironment();
    env.insert(QStringLiteral("LC_ALL"), QStringLiteral("C.UTF-8"));
    process.setProcessEnvironment(env);
    process.start(QStringLiteral("/usr/bin/kscreen-doctor"), args);
    if (!process.waitForFinished(timeout)) {
        process.kill();
        process.waitForFinished(1000);
        return {false, {}};
    }
    return {process.exitStatus() == QProcess::NormalExit && process.exitCode() == 0,
            QString::fromUtf8(process.readAllStandardOutput())};
}

Output parseOutput(QString report)
{
    report.remove(QRegularExpression(QStringLiteral(R"(\x1b\[[0-?]*[ -/]*[@-~])")));
    Output output;
    bool dsi = false, enabled = false, connected = false;
    for (const auto &raw : report.split('\n')) {
        const auto line = raw.trimmed();
        if (line.startsWith("Output: ")) {
            if (dsi)
                break;
            const auto fields = line.simplified().split(' ');
            dsi = fields.size() >= 3 && fields[2] == "DSI-1";
            continue;
        }
        if (!dsi)
            continue;
        enabled |= line == "enabled";
        connected |= line == "connected";
        if (line == "HDR: disabled" || line == "HDR: incapable")
            output.sdrReady = true;
        if (line.startsWith("Color profile source: "))
            output.source = line.sliced(22);
        if (line == "Color power preference: prefer accuracy")
            output.preferAccuracy = true;
        if (line.startsWith("ICC profile: "))
            output.profile = line.sliced(13);
    }
    output.sdrReady = output.sdrReady && enabled && connected && !output.source.isEmpty() &&
                      !output.profile.isEmpty();
    return output;
}

Output currentOutput(int timeout)
{
    const auto [ok, report] = kscreen({QStringLiteral("-o")}, timeout);
    return ok ? parseOutput(report) : Output{};
}

QString colorPreference(bool accuracy)
{
    return accuracy ? QStringLiteral("output.DSI-1.colorPowerTradeoff.preferAccuracy")
                    : QStringLiteral("output.DSI-1.colorPowerTradeoff.preferEfficiency");
}

static bool selectProfile(const QString &source, const QString &path, bool accuracy)
{
    const auto result = kscreen({QStringLiteral("output.DSI-1.iccprofile.") + path,
                                 QStringLiteral("output.DSI-1.colorProfileSource.") + source,
                                 colorPreference(accuracy)});
    if (!result.first)
        return false;

    // KScreen can acknowledge a request before the next output-state snapshot.
    QDeadlineTimer deadline(1500);
    do {
        const auto state = currentOutput(std::clamp<qint64>(deadline.remainingTime(), 100, 600));
        if (state.sdrReady && state.source == source && state.profile == (path.isEmpty() ? "none" : path) &&
            state.preferAccuracy == accuracy)
            return true;
        QThread::msleep(50);
    } while (!deadline.hasExpired());
    return false;
}

bool setIcc(const QString &path, bool accuracy)
{
    return selectProfile(QStringLiteral("ICC"), path, accuracy);
}

bool setSrgb(bool accuracy)
{
    return selectProfile(QStringLiteral("sRGB"), {}, accuracy);
}

}

namespace {

using namespace white_balance;
constexpr int switchToAmbient = 42;

class Patch : public QWidget {
public:
    explicit Patch(QWidget *parent) : QWidget(parent)
    {
        setMinimumHeight(235);
        setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
        setAccessibleName(local("White and gray preview", "Beyaz ve gri önizleme"));
    }

    void setWhite(Rgb white)
    {
        white_ = white;
        update();
    }

protected:
    void paintEvent(QPaintEvent *) override
    {
        QPainter painter(this);
        auto color = [&](int gray) {
            const auto rgb = preview(gray, white_);
            return QColor(rgb[0], rgb[1], rgb[2]);
        };
        const int strip = 38;
        painter.fillRect(0, 0, width(), height() - strip - 4, color(255));
        constexpr std::array tones{32, 64, 96, 128, 160, 192, 224};
        for (std::size_t i = 0; i < tones.size(); ++i) {
            const int left = width() * i / tones.size();
            const int right = width() * (i + 1) / tones.size();
            painter.fillRect(left, height() - strip, right - left, strip, color(tones[i]));
        }
    }

private:
    Rgb white_ = neutral;
};

class Window : public QWidget {
public:
    explicit Window(QScreen *panelScreen)
        : panelScreen_(panelScreen)
    {
        setWindowTitle(local("O82 White Balance", "O82 Beyaz Ayarı"));
        setStyleSheet(QStringLiteral(
            "QWidget { background: #252525; color: #f5f5f5; }"
            "QPushButton, QSpinBox { background: #424242; padding: 8px; border-radius: 4px; }"
            "QPushButton:focus, QSpinBox:focus { border: 2px solid #d4d4d4; }"
            "QPushButton:disabled, QSpinBox:disabled { color: #999999; }"
            "QSlider::groove:horizontal { height: 7px; background: #585858; border-radius: 3px; }"
            "QSlider::sub-page:horizontal { background: #969696; border-radius: 3px; }"
            "QSlider::handle:horizontal { width: 26px; margin: -11px 0; background: #f2f2f2; border-radius: 4px; }"
            "QSlider::handle:horizontal:disabled { background: #777777; }"));

        auto *layout = new QVBoxLayout(this);
        layout->setContentsMargins(24, 18, 24, 18);
        layout->setSpacing(11);
        auto *titleRow = new QHBoxLayout;
        auto *title = new QLabel(windowTitle(), this);
        auto font = title->font();
        font.setPointSize(font.pointSize() + 9);
        font.setBold(true);
        title->setFont(font);
        titleRow->addWidget(title);
        titleRow->addStretch();
        auto *exit = new QPushButton(local("Close", "Kapat"), this);
        exit->setMinimumHeight(42);
        connect(exit, &QPushButton::clicked, this, &QWidget::close);
        titleRow->addWidget(exit);
        layout->addLayout(titleRow);
        auto *hint = new QLabel(local(
            "Hold the white card beside the white area. Keep the room lighting and screen brightness steady.",
            "Beyaz kartı beyaz alanın yanına tut. Ortam ışığını ve ekran parlaklığını sabit tut."), this);
        hint->setWordWrap(true);
        layout->addWidget(hint);
        source_ = new QComboBox(this);
        source_->setAccessibleName(local("Base profile", "Taban profil"));
        source_->setMinimumHeight(42);
        source_->addItem(local("Default sRGB", "Varsayılan sRGB"));
        source_->addItem(local("Factory sRGB D65", "Fabrika sRGB D65"));
        source_->addItem(local("Factory P3 D65", "Fabrika P3 D65"));
        layout->addWidget(source_);

        patch_ = new Patch(this);
        layout->addWidget(patch_, 1);

        auto *grid = new QGridLayout;
        grid->setHorizontalSpacing(18);
        grid->setVerticalSpacing(4);
        const std::array labels{local("Red", "Kırmızı"), local("Green", "Yeşil"), local("Blue", "Mavi")};
        for (std::size_t channel = 0; channel < levels_.size(); ++channel) {
            auto *label = new QLabel(labels[channel], this);
            auto *slider = new QSlider(Qt::Horizontal, this);
            auto *number = new QSpinBox(this);
            slider->setAccessibleName(labels[channel]);
            number->setAccessibleName(labels[channel]);
            slider->setMinimumHeight(42);
            number->setMinimumHeight(39);
            slider->setRange(minimum, maximum);
            number->setRange(minimum, maximum);
            slider->setValue(maximum);
            number->setValue(maximum);
            label->setBuddy(slider);
            levels_[channel] = slider;
            numbers_[channel] = number;
            connect(slider, &QSlider::valueChanged, number, &QSpinBox::setValue);
            connect(number, &QSpinBox::valueChanged, slider, &QSlider::setValue);
            connect(slider, &QSlider::valueChanged, this, [this] {
                patch_->setWhite(factory_.isEmpty() ? white() : neutral);
                apply_->setEnabled(allowed_ && !savedPath_.isEmpty() && savedWhite_ == white());
                if (!factory_.isEmpty())
                    previewTimer_.start();
            });
            grid->addWidget(label, channel, 0);
            grid->addWidget(slider, channel, 1);
            grid->addWidget(number, channel, 2);
        }
        grid->setColumnStretch(1, 1);
        layout->addLayout(grid);

        status_ = new QLabel(this);
        status_->setWordWrap(true);
        status_->setTextFormat(Qt::PlainText);
        status_->setMinimumHeight(34);
        layout->addWidget(status_);

        auto *buttons = new QHBoxLayout;
        auto *ambient = new QPushButton(local("Adapt to room light…", "Ortam ışığına uyarla…"), this);
        reset_ = new QPushButton(local("Reset sliders", "Sıfırla"), this);
        detach_ = new QPushButton(local("Return to sRGB", "sRGB’ye dön"), this);
        save_ = new QPushButton(local("Save ICC…", "ICC kaydet…"), this);
        apply_ = new QPushButton(local("Apply saved ICC", "Kaydedileni uygula"), this);
        for (auto *button : {ambient, reset_, detach_, save_, apply_})
            button->setMinimumHeight(46);
        buttons->addWidget(ambient);
        buttons->addWidget(reset_);
        buttons->addWidget(detach_);
        buttons->addStretch();
        buttons->addWidget(save_);
        buttons->addWidget(apply_);
        layout->addLayout(buttons);

        connect(ambient, &QPushButton::clicked, this, [] { QApplication::exit(switchToAmbient); });
        connect(reset_, &QPushButton::clicked, this, [this] {
            for (auto *slider : levels_)
                slider->setValue(maximum);
        });
        connect(save_, &QPushButton::clicked, this, &Window::saveProfile);
        connect(apply_, &QPushButton::clicked, this, &Window::applyProfile);
        connect(detach_, &QPushButton::clicked, this, &Window::returnToSrgb);
        new QShortcut(QKeySequence(Qt::Key_Escape), this, [this] { close(); });
        previewTimer_.setSingleShot(true);
        previewTimer_.setInterval(220);
        connect(&previewTimer_, &QTimer::timeout, this, [this] {
            if (!updateFactoryPreview()) {
                stopFactoryPreview();
                const QSignalBlocker blocker(source_);
                source_->setCurrentIndex(0);
                refresh();
                status_->setText(local("The factory preview was interrupted.", "Fabrika önizlemesi kesildi."));
            }
        });
        connect(source_, &QComboBox::currentIndexChanged, this, &Window::chooseSource);
        refresh();
    }

    ~Window() override { stopFactoryPreview(); }

    void selectFactorySrgb() { source_->setCurrentIndex(1); }

private:
    Rgb white() const
    {
        return {levels_[0]->value(), levels_[1]->value(), levels_[2]->value()};
    }

    bool onPanel() const
    {
        return panelScreen_ && (!windowHandle() || !windowHandle()->screen() ||
                                windowHandle()->screen() == panelScreen_);
    }

    void refresh()
    {
        const bool panel = onPanel() && supportedPanel();
        const auto state = panel ? currentOutput() : Output{};
        const bool isPreview = state.sdrReady && !livePath_.isEmpty() && state.profile == livePath_ &&
                               state.source == "ICC" && state.preferAccuracy;
        const bool isSrgb = state.sdrReady && state.source == "sRGB" && state.profile == "none";
        allowed_ = isSrgb || isPreview;
        source_->setEnabled(allowed_);
        const bool hasIcc = state.sdrReady && state.source == "ICC" && !isPreview;
        for (auto *slider : levels_)
            slider->setEnabled(allowed_);
        for (auto *number : numbers_)
            number->setEnabled(allowed_);
        patch_->setWhite(allowed_ && factory_.isEmpty() ? white() : neutral);
        reset_->setEnabled(allowed_);
        save_->setEnabled(allowed_);
        apply_->setEnabled(allowed_ && !savedPath_.isEmpty() && savedWhite_ == white());
        detach_->setVisible(hasIcc);
        if (hasIcc)
            status_->setText(local("The panel is using an ICC profile. Return to sRGB to adjust the white sample.",
                                    "Ekranda bir ICC profili etkin. Beyaz örneği ayarlamak için sRGB’ye dön."));
        else if (!allowed_)
            status_->setText(local("The O82 panel needs the SDR sRGB baseline with the kernel preset idle.",
                                    "O82 panelinde SDR sRGB ve kapalı çekirdek renk profili gerekiyor."));
        else
            status_->setText(local("Adjust the white sample, then save the profile.", "Beyaz alanı ayarla, ardından profili kaydet."));
    }

    bool ready()
    {
        if (onPanel() && supportedPanel()) {
            const auto state = currentOutput();
            if (state.sdrReady && ((factory_.isEmpty() && state.source == "sRGB" && state.profile == "none") ||
                                  (!factory_.isEmpty() && state.source == "ICC" && state.preferAccuracy &&
                                   !livePath_.isEmpty() && state.profile == livePath_)))
                return true;
        }
        refresh();
        return false;
    }

    void stopFactoryPreview()
    {
        previewTimer_.stop();
        if (liveDirectory_) {
            const auto state = currentOutput();
            const bool ownPreview = !livePath_.isEmpty() && state.profile == livePath_;
            const bool incompleteSelection = previewSelectionFailed_ && state.source == "ICC" &&
                                             state.profile == "none";
            if (ownPreview || incompleteSelection) {
                const auto result = kscreen({QStringLiteral("output.DSI-1.iccprofile."),
                                             QStringLiteral("output.DSI-1.colorProfileSource.sRGB"),
                                             colorPreference(originalAccuracy_)});
                if (!result.first || (!livePath_.isEmpty() && currentOutput().profile == livePath_)) {
                    // Retain the selected file if the compositor cannot restore the previous state.
                    liveDirectory_->setAutoRemove(false);
                }
            }
        }
        previewSelectionFailed_ = false;
        livePath_.clear();
        liveDirectory_.reset();
        factory_.clear();
    }

    bool updateFactoryPreview()
    {
        if (!liveDirectory_ || factory_.isEmpty() || !supportedPanel() || !onPanel())
            return false;
        const auto state = currentOutput();
        if (!state.sdrReady ||
            (livePath_.isEmpty() ? (state.source != "sRGB" || state.profile != "none")
                                 : (state.source != "ICC" || state.profile != livePath_)))
            return false;
        const auto path = liveDirectory_->filePath(QStringLiteral("preview-%1.icc").arg(++sequence_));
        QString error;
        if (!save(path, white(), &error, factory_))
            return false;
        const auto previous = livePath_;
        const bool applied = setIcc(path, true);
        if (!applied) {
            previewSelectionFailed_ = true;
            if (currentOutput().profile == path)
                livePath_ = path;
            else
                QFile::remove(path);
            return false;
        }
        livePath_ = path;
        if (!previous.isEmpty())
            QFile::remove(previous);
        return true;
    }

    void chooseSource(int index)
    {
        stopFactoryPreview();
        savedPath_.clear();
        patch_->setWhite(white());
        if (index == 0) {
            refresh();
            return;
        }

        const auto state = currentOutput();
        if (supportedPanel() && onPanel() && state.sdrReady && state.source == "sRGB" && state.profile == "none") {
            originalAccuracy_ = state.preferAccuracy;
            const auto data = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
            const auto name = index == 1 ? "srgb" : "p3";
            QFile input(QDir(data).filePath(QStringLiteral("icc/uke-o82-factory-preview-%1-d65.icc").arg(name)));
            if (input.open(QIODevice::ReadOnly) && input.size() > 0 && input.size() < 8 * 1024 * 1024) {
                factory_ = input.readAll();
                liveDirectory_ = std::make_unique<QTemporaryDir>(
                    QDir(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation))
                        .filePath(QStringLiteral("uke-o82-white-live-XXXXXX")));
                if (liveDirectory_->isValid() && updateFactoryPreview()) {
                    patch_->setWhite(neutral);
                    refresh();
                    return;
                }
            }
        }

        stopFactoryPreview();
        const QSignalBlocker blocker(source_);
        source_->setCurrentIndex(0);
        refresh();
        status_->setText(local("The selected factory profile could not be opened.",
                                "Seçilen fabrika profili açılamadı."));
    }

    void saveProfile()
    {
        if (!ready())
            return;
        QDir data(QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation));
        if (!data.mkpath(QStringLiteral("icc"))) {
            status_->setText(local("Could not create the ICC directory.", "ICC klasörü oluşturulamadı."));
            return;
        }
        QFileDialog dialog(this, local("Save white balance", "Beyaz ayarını kaydet"), data.filePath("icc"),
                           local("ICC profile (*.icc)", "ICC profili (*.icc)"));
        dialog.setAcceptMode(QFileDialog::AcceptSave);
        dialog.setDefaultSuffix(QStringLiteral("icc"));
        dialog.selectFile(QStringLiteral("uke-o82-white-balance.icc"));
        if (dialog.exec() != QDialog::Accepted || !ready())
            return;

        const auto path = dialog.selectedFiles().constFirst();
        QString error;
        if (!save(path, white(), &error, factory_)) {
            status_->setText(local("Profile could not be saved. %1", "Profil kaydedilemedi. %1").arg(error));
            return;
        }
        savedPath_ = QFileInfo(path).absoluteFilePath();
        savedWhite_ = white();
        apply_->setEnabled(true);
        status_->setText(local("Saved %1", "%1 kaydedildi").arg(QFileInfo(path).fileName()));
    }

    void applyProfile()
    {
        if (savedPath_.isEmpty() || savedWhite_ != white() || !ready())
            return;
        const QString path = savedPath_;
        if (!QFileInfo(path).isFile() || QFileInfo(path).isSymLink()) {
            status_->setText(local("Save the profile again.", "Profili yeniden kaydet."));
            return;
        }

        // Hide the colored preview before KWin applies the saved correction.
        hide();
        previewTimer_.stop();
        const bool accuracy = !factory_.isEmpty() || currentOutput().preferAccuracy;
        if (setIcc(path, accuracy)) {
            livePath_.clear();
            QApplication::quit();
            return;
        }
        showFullScreen();
        refresh();
        status_->setText(local("KWin could not verify the saved profile selection.",
                                "KWin kaydedilen profilin seçimini doğrulayamadı."));
    }

    void returnToSrgb()
    {
        if (!onPanel() || !supportedPanel())
            return;
        const auto state = currentOutput();
        if (!state.sdrReady || state.source != "ICC") {
            refresh();
            return;
        }
        kscreen({QStringLiteral("output.DSI-1.iccprofile."),
                 QStringLiteral("output.DSI-1.colorProfileSource.sRGB")});
        refresh();
    }

    QPointer<QScreen> panelScreen_;
    Patch *patch_;
    QComboBox *source_;
    QLabel *status_;
    QPushButton *reset_;
    QPushButton *detach_;
    QPushButton *save_;
    QPushButton *apply_;
    std::array<QSlider *, 3> levels_{};
    std::array<QSpinBox *, 3> numbers_{};
    bool allowed_ = false;
    QString savedPath_;
    Rgb savedWhite_ = neutral;
    QByteArray factory_;
    QTimer previewTimer_;
    std::unique_ptr<QTemporaryDir> liveDirectory_;
    QString livePath_;
    bool originalAccuracy_ = false;
    bool previewSelectionFailed_ = false;
    int sequence_ = 0;
};

QScreen *panelScreen()
{
    const auto screens = QGuiApplication::screens();
    const auto match = std::find_if(screens.begin(), screens.end(),
                                   [](const QScreen *screen) { return screen->name() == "DSI-1"; });
    if (match != screens.end())
        return *match;
    // Older Qt Wayland backends can omit the connector name.
    return screens.size() == 1 && currentOutput().sdrReady ? screens.first() : nullptr;
}

bool runChecks()
{
    const auto report = QStringLiteral(
        "\x1b[32mOutput: 1 DSI-1\x1b[0m\n\tenabled\n\tconnected\n\tHDR: incapable\n"
        "\tICC profile: none\n\tColor profile source: sRGB\n"
        "Output: 2 DP-1\n\tHDR: enabled\n\tICC profile: /other.icc\n");
    const auto state = parseOutput(report);
    return white_balance::selfTest() && ambientSelfTest() && state.sdrReady && state.profile == "none" && state.source == "sRGB" &&
           !parseOutput(QStringLiteral("Output: 2 DP-1\n\tenabled\n")).sdrReady;
}

int runManual(QApplication &app, bool startFactory)
{
    auto *screen = panelScreen();
    Window window(screen);
    window.winId();
    if (screen)
        window.windowHandle()->setScreen(screen);
    window.showFullScreen();
    if (startFactory)
        QTimer::singleShot(0, &window, &Window::selectFactorySrgb);

    QDBusInterface saver(QStringLiteral("org.freedesktop.ScreenSaver"), QStringLiteral("/ScreenSaver"),
                         QStringLiteral("org.freedesktop.ScreenSaver"));
    saver.setTimeout(1700);
    const QDBusReply<uint> cookie = saver.call(QStringLiteral("Inhibit"), window.windowTitle(),
                                             local("Matching the white card", "Beyaz kart eşleniyor"));
    const int result = app.exec();
    if (cookie.isValid())
        saver.call(QStringLiteral("UnInhibit"), cookie.value());
    return result;
}

}

int main(int argc, char **argv)
{
    if (argc == 2 && QByteArray(argv[1]) == "--self-test") {
        if (!runChecks())
            return EXIT_FAILURE;
        qInfo("O82 VCGT, preview math, ambient sensor parsing, ICC persistence and DSI state checks passed");
        return EXIT_SUCCESS;
    }

    QApplication app(argc, argv);
    const auto args = app.arguments();
    const bool startFactory = args.size() == 2 && args.at(1) == "--factory-srgb";
    const bool startAmbient = (args.size() == 2 || args.size() == 3) && args.at(1) == "--ambient";
    if (QGuiApplication::platformName().startsWith("wayland") &&
        (args.size() == 1 || startFactory || startAmbient)) {
        QLockFile lock(QDir(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation))
                           .filePath(QStringLiteral("uke-o82-white-balance.lock")));
        if (!lock.tryLock())
            return EXIT_FAILURE;

        if (startAmbient)
            return runAmbient(args.size() == 3 ? args.at(2) : QString{});
        const int result = runManual(app, startFactory);
        if (result == switchToAmbient)
            return runAmbient({});
        return result;
    }
    return EXIT_FAILURE;
}
