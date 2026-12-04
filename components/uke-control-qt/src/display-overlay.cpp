// SPDX-License-Identifier: MIT
#include "display-overlay.hpp"
#include "native.hpp"
#include <KLocalizedString>
#include <LayerShellQt/Window>
#include <QFontMetrics>
#include <QGuiApplication>
#include <QPainter>
#include <QRasterWindow>
#include <QScreen>
#include <QSocketNotifier>
#include <memory>
#include <utility>

namespace uq {
namespace {
class OverlayWindow : public QRasterWindow {
public:
  explicit OverlayWindow(QScreen *screen) {
    setSurfaceType(QSurface::RasterSurface);
    auto format=requestedFormat();
    format.setAlphaBufferSize(8);
    setFormat(format);
    if (screen) setScreen(screen);
    setTitle(i18n("DPU display monitor"));
    setFlags(Qt::FramelessWindowHint | Qt::Tool | Qt::WindowTransparentForInput | Qt::WindowDoesNotAcceptFocus);
    auto *layer=LayerShellQt::Window::get(this);
    layer->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorTop) |
                      LayerShellQt::Window::AnchorLeft);
    layer->setLayer(LayerShellQt::Window::LayerOverlay);
    layer->setExclusiveZone(-1);
    layer->setMargins(QMargins(10,10,0,0));
    layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
    layer->setScope("uke-display-monitor");
    const QFontMetrics metrics(font_);
    resize(metrics.horizontalAdvance(i18n("DPU timing is unavailable")) + 40,metrics.height() * 2 + 22);
  }

  void display(const QString &timing,const QString &detail) {
    if (timing==timing_ && detail==detail_) return;
    timing_=timing;
    detail_=detail;
    const QFontMetrics metrics(font_);
    resize(qMax(metrics.horizontalAdvance(timing_),metrics.horizontalAdvance(detail_)) + 30,
           metrics.height()*2 + 22);
    update();
  }

protected:
  void paintEvent(QPaintEvent *) override {
    QPainter painter(this);
    painter.setCompositionMode(QPainter::CompositionMode_Source);
    painter.fillRect(QRect(QPoint(),size()),Qt::transparent);
    painter.setCompositionMode(QPainter::CompositionMode_SourceOver);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(QColor(25,27,30,200));
    painter.drawRoundedRect(QRect(QPoint(),size()).adjusted(0,0,-1,-1),9,9);
    painter.setPen(Qt::white);
    painter.setFont(font_);
    const QFontMetrics metrics(font_);
    painter.drawText(15,8+metrics.ascent(),timing_);
    painter.drawText(15,12+metrics.height()+metrics.ascent(),detail_);
  }

private:
  const QFont font_=QGuiApplication::font();
  QString timing_,detail_;
};

using OverlayState = std::unique_ptr<UkeQtOverlayWindow, decltype(&uke_qt_overlay_window_drop)>;

class OverlayBinding : public QObject {
public:
  OverlayBinding(OverlayWindow &window, OverlayState state) : window_(window), state_(std::move(state)) {}

  ~OverlayBinding() override {
    watchPanel(-1);
    sessionNotifier_.reset();
  }

  void start() {
    dispatch(UkeQtOverlayStart);
    const auto outputsChanged = [this] { dispatch(UkeQtOverlayOutputsChanged); };
    connect(qGuiApp, &QGuiApplication::screenAdded, this, outputsChanged, Qt::QueuedConnection);
    connect(qGuiApp, &QGuiApplication::screenRemoved, this, outputsChanged, Qt::QueuedConnection);
    for (auto *screen:QGuiApplication::screens())
      connect(screen, &QScreen::refreshRateChanged, this, outputsChanged, Qt::QueuedConnection);
    sessionNotifier_ = std::make_unique<QSocketNotifier>(
        uke_qt_overlay_window_session_fd(state_.get()), QSocketNotifier::Read, this);
    connect(sessionNotifier_.get(), &QSocketNotifier::activated, this, [this] {
      dispatch(UkeQtOverlaySessionReady);
    });
  }

private:
  void dispatch(UkeQtOverlayInput input) {
    const UkeQtOverlayToolkit toolkit{
      this,
      [](void *context, std::int32_t descriptor) { static_cast<OverlayBinding *>(context)->watchPanel(descriptor); },
      [](void *context, UkeQtOverlayUpdate update) { static_cast<OverlayBinding *>(context)->present(update); },
      [](void *) { QCoreApplication::quit(); },
    };
    uke_qt_overlay_window_dispatch(state_.get(), input, &toolkit);
  }

  void watchPanel(std::int32_t descriptor) {
    if (auto *retired = panelNotifier_.release()) {
      retired->setEnabled(false);
      retired->disconnect(this);
      retired->deleteLater();
    }
    if (descriptor < 0) return;
    panelNotifier_ = std::make_unique<QSocketNotifier>(descriptor, QSocketNotifier::Read, this);
    connect(panelNotifier_.get(), &QSocketNotifier::activated, this, [this] { dispatch(UkeQtOverlayFrameReady); });
  }

  static QString modeText(UkeQtOverlayUpdate update) {
    switch (update.mode) {
    case UkeQtOverlayActiveVrr:
      return update.nominal ? i18n("VRR on · up to %1 Hz", update.nominal) : i18n("VRR is on");
    case UkeQtOverlayInactiveVrr:
      return update.nominal ? i18n("VRR off · mode %1 Hz", update.nominal) : i18n("VRR is off");
    case UkeQtOverlayNominalOnly:
      return i18n("Configured mode %1 Hz", update.nominal);
    case UkeQtOverlayUnknown:
      return i18n("The driver did not report VRR.");
    }
    return {};
  }

  void present(UkeQtOverlayUpdate update) {
    switch (update.phase) {
    case UkeQtOverlayNoPanel:
      window_.display(i18n("DPU timing is unavailable"), i18n("Wake the built-in display to measure its refresh rate."));
      break;
    case UkeQtOverlayWaiting:
      window_.display(i18n("Waiting for DPU frames…"), modeText(update));
      break;
    case UkeQtOverlayMeasuring:
      window_.display(i18n("DPU %1 Hz", update.frequency), modeText(update));
      break;
    case UkeQtOverlayStopped:
      window_.display(i18n("DPU timing is unavailable"), i18n("The display driver stopped delivering frame events."));
      break;
    case UkeQtOverlayInactive:
      window_.display(i18n("DPU measurement paused"), i18n("The built-in display is inactive."));
      break;
    }
  }

  OverlayWindow &window_;
  OverlayState state_;
  std::unique_ptr<QSocketNotifier> panelNotifier_;
  std::unique_ptr<QSocketNotifier> sessionNotifier_;
};
}

int runDisplayOverlay() {
  const auto open = uke_qt_overlay_window_open(QGuiApplication::platformName().startsWith("wayland"));
  OverlayState state(open.window, uke_qt_overlay_window_drop);
  if (!state) return open.status;
  QScreen *builtin=nullptr;
  for (auto *screen:QGuiApplication::screens())
    if (screen->name().startsWith("DSI-") || screen->name().startsWith("eDP-")) { builtin=screen; break; }
  OverlayWindow window(builtin);
  OverlayBinding overlay(window, std::move(state));
  overlay.start();
  window.show();
  return QCoreApplication::exec();
}
} // namespace uq
