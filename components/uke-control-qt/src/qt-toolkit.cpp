// SPDX-License-Identifier: MIT
#include "bridge.hpp"
#include "display-overlay.hpp"
#include "face-enrollment-preview.hpp"
#include "first-setup-face.hpp"
#include "theme-icons.hpp"
#include "uke-control-qt-model/src/time_plot.cxxqt.h"
#include <KIconTheme>
#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <KStyleManager>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QCommandLineParser>
#include <QQuickStyle>
#include <QtWidgets>
#include "native.hpp"
#include <memory>
#include <stdexcept>

namespace {
QString styleNotice(const QApplication &app) {
  if (QStyleFactory::keys().contains("Breeze", Qt::CaseInsensitive))
    return {};
  return "Breeze Qt style is unavailable; using the installed native " +
         app.style()->objectName() + " style. Install plasma-breeze-qt6 for Breeze.";
}

std::int32_t appearance(void *context) noexcept {
  auto &app = *static_cast<QApplication *>(context);
  const auto styles = QStyleFactory::keys();
  const bool breeze = styles.contains("Breeze", Qt::CaseInsensitive);
  const auto notice = styleNotice(app);
  uq::ThemeIcons themeIcons;
  // Finish deferred icon/color-scheme startup before reporting actual values.
  // No frontend window or client query has been constructed on this path.
  app.processEvents(QEventLoop::ExcludeUserInputEvents);
  const auto font = app.font();
  const QFontInfo resolvedFont(font);
  QJsonObject icons;
  QJsonObject resolvedNames;
  const auto names = themeIcons.names();
  for (auto it = names.begin(); it != names.end(); ++it) {
    const auto name = it.value().toString();
    icons.insert(it.key(), !QIcon::fromTheme(name).pixmap(32, 32).isNull());
    resolvedNames.insert(it.key(), name);
  }
  QJsonObject environment;
  for (const auto *key : {"XDG_CURRENT_DESKTOP", "KDE_SESSION_VERSION",
                          "QT_QPA_PLATFORMTHEME", "QT_STYLE_OVERRIDE"})
    environment.insert(QString::fromLatin1(key), qEnvironmentVariable(key));
  QJsonObject palette;
  for (const auto &role :
       std::initializer_list<std::pair<const char *, QPalette::ColorRole>>{
           {"window", QPalette::Window},
           {"base", QPalette::Base},
           {"windowText", QPalette::WindowText},
           {"highlight", QPalette::Highlight},
           {"highlightedText", QPalette::HighlightedText}})
    palette.insert(QString::fromLatin1(role.first),
                   app.palette().color(role.second).name());
  const QJsonObject result{
      {"schema", "org.uke.control.qt-appearance.v1"},
      {"style",
       QJsonObject{{"objectName", app.style()->objectName()},
                   {"metaClass", QString::fromLatin1(
                                     app.style()->metaObject()->className())},
                   {"breezeAvailable", breeze},
                   {"availableStyles", QJsonArray::fromStringList(styles)}}},
      {"icons", QJsonObject{{"theme", QIcon::themeName()},
                            {"resolvedTheme", KIconTheme::current()},
                            {"fallbackTheme", QIcon::fallbackThemeName()},
                            {"names", resolvedNames},
                            {"available", icons}}},
      {"font", QJsonObject{{"family", font.family()},
                           {"resolvedFamily", resolvedFont.family()},
                           {"pointSize", font.pointSizeF()},
                           {"pixelSize", font.pixelSize()},
                           {"weight", int(font.weight())}}},
      {"palette", palette},
      {"platform", QGuiApplication::platformName()},
      {"quickStyle", QQuickStyle::name()},
      {"environment", environment},
      {"notice", notice}};
  QTextStream(stdout) << QJsonDocument(result).toJson(QJsonDocument::Compact)
                      << Qt::endl;
  return 0;
}

std::int32_t openDesktop(void *context, const char *document, const char *action,
                         const char *topic, bool readOnly, bool waydroid) noexcept {
  auto &app = *static_cast<QApplication *>(context);
  try {
    const bool firstFace = topic && QByteArrayView(topic) == "first-face-enrollment";
    if (firstFace) {
      topic = "face-unlock";
      if (document || readOnly || action || waydroid || !first_setup::firstFaceLogin())
        return 0;
    }
    uq::Fixture fixture;
    if (document) {
      const auto data = QJsonDocument::fromJson(QByteArray(document)).object();
      if (!data.value("results").isObject())
        throw std::runtime_error("Invalid fixture document");
      fixture = {true, data.value("results").toObject()};
    }
    uq::ThemeIcons themeIcons;
    const auto notice = styleNotice(app);
    uq::Bridge backend(fixture, readOnly);
    if (action) {
      backend.selectArea(backend.areaForAction(QString::fromUtf8(action)));
      if (!backend.openAction(QString::fromUtf8(action)))
        throw std::runtime_error(backend.message().toStdString());
    }
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend", &backend);
    engine.rootContext()->setContextProperty("themeIcons", &themeIcons);
    engine.rootContext()->setContextProperty("styleNotice", notice);
    if (firstFace)
      engine.setInitialProperties({{QStringLiteral("firstFaceSetup"), true}});
    engine.loadFromModule("org.uke.ControlQt", "Main");
    if (engine.rootObjects().isEmpty())
      return 70;
    if (topic)
      QMetaObject::invokeMethod(engine.rootObjects().first(), "openTopic", Qt::QueuedConnection,
                                Q_ARG(QVariant, QString::fromUtf8(topic)));
    if (waydroid)
      QMetaObject::invokeMethod(engine.rootObjects().first(), "openWaydroid", Qt::QueuedConnection);
    QObject::connect(&app, &QCoreApplication::aboutToQuit, &backend,
                     &uq::Bridge::cancelRead);
    return app.exec();
  } catch (const std::exception &error) {
    qCritical("%s", error.what());
    return 64;
  }
}

std::int32_t displayOverlay() noexcept { return uq::runDisplayOverlay(); }
void startupError(const char *message) noexcept { qCritical("%s", message); }

std::int32_t showHelp(const char *description, const UkeQtHelpOption *options,
                      std::size_t length, bool all) noexcept {
  QCommandLineParser help;
  help.setApplicationDescription(QString::fromUtf8(description));
  help.addHelpOption();
  help.addVersionOption();
  for (std::size_t position = 0; position < length; ++position) {
    const auto &option = options[position];
    help.addOption({QString::fromUtf8(option.name), QString::fromUtf8(option.description),
                    QString::fromUtf8(option.value)});
  }
  // The Rust parser handles the real argv. Qt renders its platform-specific help.
  help.process({QCoreApplication::arguments().value(0), all ? "--help-all" : "--help"});
  return 0;
}
}

extern "C" void *uke_qt_toolkit_open(int *argc, char **argv) noexcept {
  try {
    KIconTheme::initTheme();
    auto app = std::make_unique<QApplication>(*argc, argv);
    QCoreApplication::setApplicationName("uke-control-qt");
    QCoreApplication::setApplicationVersion(QStringLiteral(UKE_CONTROL_QT_VERSION));
    qmlRegisterType<uq::FaceEnrollmentPreview>("org.uke.settings", 1, 0, "FaceEnrollmentPreview");
    qmlRegisterType<HistoryPlot>("org.uke.settings", 1, 0, "HistoryPlot");
    qmlRegisterType<TimePlot>("org.uke.settings", 1, 0, "TimePlot");
    QCoreApplication::setOrganizationName("Uke");
    QGuiApplication::setDesktopFileName("org.uke.ControlQt");
    KStyleManager::initStyle();
    KLocalizedString::setApplicationDomain("uke-control-qt");
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
      QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    return app.release();
  } catch (const std::exception &error) {
    qCritical("%s", error.what());
    return nullptr;
  }
}

extern "C" const UkeQtApplication *uke_qt_toolkit_callbacks() noexcept {
  static const UkeQtApplication callbacks{displayOverlay, appearance, openDesktop, startupError, showHelp};
  return &callbacks;
}

extern "C" void uke_qt_toolkit_close(void *context) noexcept {
  delete static_cast<QApplication *>(context);
}
