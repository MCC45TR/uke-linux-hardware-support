// SPDX-License-Identifier: MIT
#include "../src/face-enrollment-preview.hpp"
#include "../src/face-preview-wire.hpp"
#include "../src/bridge.hpp"
#include "../src/changelog-policy.hpp"
#include "../src/cpu-boost-shortcut.hpp"
#include "../src/theme-icons.hpp"
#include "uke-control-qt-model/src/time_plot.cxxqt.h"
#include <KIconTheme>
#include <KIconLoader>
#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <KStyleManager>
#include <QAccessible>
#include <QApplication>
#include <QClipboard>
#include <QDateTime>
#include <QDesktopServices>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QTemporaryDir>
#include <QLocale>
#include <QMimeData>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlIncubator>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QtTest>
#include <QNdefNfcTextRecord>
#include <QNdefNfcUriRecord>
#include <QScopeGuard>
#include "manager-fixture.hpp"
using namespace uq;
static QQuickItem *visualItem(QQuickItem *parent, const QString &name) {
  if (!parent->isVisible())
    return nullptr;
  if (parent->objectName() == name)
    return parent;
  for (auto *child : parent->childItems())
    if (auto *found = visualItem(child, name))
      return found;
  return nullptr;
}
static QJsonObject coprRepository(const QString &id, bool enabled=true) {
  return {{"id",id},{"enabled",enabled}};
}
class KirigamiTests : public QObject {
  Q_OBJECT
  QList<QUrl> openedNfcUrls;
  Fixture fixture;
  ThemeIcons themeIcons;
  void snapshot(QQuickWindow *window, const QString &name) {
    const auto directory = qEnvironmentVariable("UKE_QT_TEST_SCREENSHOTS");
    if (directory.isEmpty())
      return;
    QVERIFY(QDir().mkpath(directory));
    QTest::qWait(350);
    const auto image = window->grabWindow();
    QVERIFY2(!image.isNull(), qPrintable(name));
    QVERIFY(image.save(directory + "/" + name + ".png"));
  }
public:
  Q_INVOKABLE void captureNfcUrl(const QUrl &url) { openedNfcUrls.append(url); }

private slots:
  void cpuBoostShortcutPreservesExistingEntriesAndRemovesOnlyItsOwnFile() {
    QTemporaryDir work;
    QVERIFY(work.isValid());
    const auto menu = work.filePath("applications");
    const auto path = work.filePath("My App");
    QFile executable(path);
    QVERIFY(executable.open(QIODevice::WriteOnly));
    QCOMPARE(executable.write("#!/usr/bin/sh\n"), 14);
    QVERIFY(executable.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner));
    executable.close();
    QVERIFY(!cpuBoostShortcut::update(menu, "relative-app", 20, 1500, false).value("done").toBool());
    QVERIFY(!cpuBoostShortcut::update(menu, path, 41, 1500, false).value("done").toBool());
    QVERIFY(!cpuBoostShortcut::update(menu, path, 20, 99, false).value("done").toBool());
    QVERIFY(!QFileInfo::exists(menu));
    QVERIFY(cpuBoostShortcut::update(menu, path, 25, 2300, false).value("done").toBool());
    const QDir directory(menu);
    const auto entries = directory.entryList({"org.uke.CpuBoost.*.desktop"}, QDir::Files);
    QCOMPARE(entries.size(), 1);
    QFile shortcut(directory.filePath(entries.first()));
    QVERIFY(shortcut.open(QIODevice::ReadOnly));
    const auto contents = shortcut.readAll();
    shortcut.close();
    QVERIFY(contents.contains("Name=My\\sApp (CPU boost)\n"));
    QVERIFY(contents.contains(QStringLiteral("Exec=/usr/bin/ukectl cpu-boost run 25 2300 -- \"%1\"\n").arg(path).toUtf8()));
    QVERIFY(!cpuBoostShortcut::update(menu, path, 20, 1000, false).value("done").toBool());
    QVERIFY(shortcut.open(QIODevice::ReadOnly));
    QCOMPARE(shortcut.readAll(), contents);
    shortcut.close();
    QVERIFY(cpuBoostShortcut::update(menu, path, 20, 1000, true).value("done").toBool());
    QVERIFY(!shortcut.exists());
    QVERIFY(shortcut.open(QIODevice::WriteOnly));
    QVERIFY(shortcut.write(contents + "Comment=Edited\n") > 0);
    shortcut.close();
    QVERIFY(!cpuBoostShortcut::update(menu, path, 20, 1000, true).value("done").toBool());
    QVERIFY(shortcut.exists());
  }

  void initTestCase() {
    fixture = Fixture::load(qEnvironmentVariable("UKE_QT_TEST_FIXTURE", FIXTURE_PATH));
    const auto boot = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.update-status.v1","available":true,"complete":true,"read_only":true,
      "running_kernel":"7.3.1-1500","current_slot":"b","next_boot_slot":"b","pending_slot_switch":false,
      "slots":[
        {"slot":"a","kernel_release":"7.3.1-1400","bootable":true,"boot_successful":false,"matches_running_kernel":false},
        {"slot":"b","kernel_release":"7.3.1-1500","bootable":true,"boot_successful":true,"matches_running_kernel":true}],
      "kernel_approval":{"state":"accepted","running_kernel_approved":true,"latest_update_approved":true,
        "accepted_kernel":"7.3.1-1500","accepted_slot":"b","accepted_kernel_verified":true,
        "phase":"stable","candidate_kernel":null,"last_failed_kernel":null},"issues":[]
    })").object();
    fixture.results.insert("update.status", QJsonObject{{"data",boot}});
  }
  void staleReleaseFeedsCannotReplaceTheBundledHistory() {
    const QVariant newer = QVariantMap{{"version", "Uke Control Qt 1.101.0"}};
    const QVariant current = QVariantMap{{"version", "Uke Control Qt 1.100.0"}};
    const QVariant previous = QVariantMap{{"version", "Uke Control Qt 1.99.2"}};
    const QVariantList bundled{current, previous};
    QVERIFY(!uq::changelog::coversHistory({}, bundled));
    QVERIFY(!uq::changelog::coversHistory({previous, current}, bundled));
    QVERIFY(!uq::changelog::coversHistory({newer, previous}, bundled));
    QVERIFY(uq::changelog::coversHistory(bundled, bundled));
    QVERIFY(uq::changelog::coversHistory({newer, current, previous}, bundled));
  }

  void keyboardPreferencesAreReadOnlyInSimulation() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.simulation());
    const auto values = bridge.keyboardPreferences();
    for (const auto *name : {"showTab", "keyPreview", "slideToHide", "ansi", "numberPad"}) {
      const auto key = QString::fromLatin1(name);
      const auto current = values.value(key);
      QCOMPARE(current.metaType().id(), int(QMetaType::Bool));
      QVERIFY(!bridge.setKeyboardPreference(key, !current.toBool()));
      QCOMPARE(bridge.keyboardPreferences().value(key), current);
    }
    const auto height = QStringLiteral("staticPercent");
    QVERIFY(!bridge.setKeyboardPreference(height, 70));
    QCOMPARE(bridge.keyboardPreferences().value(height), values.value(height));
  }
  void facePreviewRejectsInvalidGeometryAndProgress() {
    std::array<std::uint32_t, 5> header{0x554b4650, 360, 270, FacePreviewFrame::HoldStill, 2};
    QByteArray packet(FacePreviewFrame::frameBytes, '\0');
    std::memcpy(packet.data(), header.data(), FacePreviewFrame::headerBytes);
    const auto frame = FacePreviewFrame::read(packet.constData());
    QVERIFY(frame.has_value());
    QCOMPARE(frame->image.size(), QSize(360, 270));
    QCOMPARE(frame->image.format(), QImage::Format_RGB16);
    QCOMPARE(frame->accepted, 2);
    QCOMPARE(frame->framing, FacePreviewFrame::HoldStill);
    header[3] = FacePreviewFrame::LookForward;
    header[4] = 4;
    std::memcpy(packet.data(), header.data(), FacePreviewFrame::headerBytes);
    const auto motion = FacePreviewFrame::read(packet.constData());
    QVERIFY(motion.has_value());
    QCOMPARE(motion->framing, FacePreviewFrame::LookForward);
    QCOMPARE(motion->accepted, 4);
    header[1] = 361;
    std::memcpy(packet.data(), header.data(), FacePreviewFrame::headerBytes);
    QVERIFY(!FacePreviewFrame::read(packet.constData()));
    header[1] = 270;
    header[2] = 360;
    header[3] = FacePreviewFrame::Dark;
    std::memcpy(packet.data(), header.data(), FacePreviewFrame::headerBytes);
    const auto portrait = FacePreviewFrame::read(packet.constData());
    QVERIFY(portrait.has_value());
    QCOMPARE(portrait->image.size(), QSize(270, 360));
    QCOMPARE(portrait->framing, FacePreviewFrame::Dark);
    header[4] = 5;
    std::memcpy(packet.data(), header.data(), FacePreviewFrame::headerBytes);
    QVERIFY(!FacePreviewFrame::read(packet.constData()));
  }
  void bootEventSummaryReadsOnlyOnRequest() {
    Settings settings(fixture);
    settings.scanBootEvents();
    QVERIFY(settings.bootEvents().isEmpty());
    QVERIFY(settings.open("system-errors"));
    QVERIFY(settings.bootEvents().isEmpty());

    QSignalSpy changed(&settings, &Settings::bootEventsChanged);
    settings.scanBootEvents();
    QCOMPARE(changed.size(), 1);
    const auto boots = settings.bootEvents().value("boots").toList();
    QCOMPARE(boots.size(), 2);
    const auto current = boots.first().toMap();
    const auto older = boots.last().toMap();
    QVERIFY(current.value("available").toBool());
    QVERIFY(current.value("clipped").toBool());
    QCOMPARE(current.value("kernel").toString(), QStringLiteral("7.3.7-8"));
    QVERIFY(!older.value("available").toBool());
    QVERIFY(older.value("kernel").toString().isEmpty());
    const auto rows = current.value("rows").toList();
    QCOMPARE(rows.size(), 3);
    QCOMPARE(rows[0].toMap().value("title").toString(), i18n("Invalid backup GPT"));
    QVERIFY(rows[0].toMap().value("detail").toString().contains(i18n("%1–%2 µs after boot", 850123, 851363)));
    QVERIFY(rows[1].toMap().value("detail").toString().contains(i18n("Error number %1", -5)));
    QVERIFY(rows[2].toMap().value("detail").toString().contains(i18n("Suppressed %1", 14)));
  }
  void displayModesFollowSelectedDepthAndReportOlderBackend() {
    auto displayFixture = fixture;
    const auto report = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.display.plan.v1","rgb_bpc":8,"layer_mixers":4,"dp_payload_kbps":12960000,
      "cards":[{"outputs":[{"kind":"DisplayPort","id":93,
      "options":[{"width":1920,"height":1080,"refresh_millihertz":60000,"reason":"within_known_budgets"}],
      "requires_link_information_or_dsc":[{"width":3840,"height":2160,"refresh_millihertz":60000,"reason":"requires_dsc_negotiation"}],
      "rejected":[]}]}]})").object();
    displayFixture.results.insert("display.plan-rgb8", QJsonObject{{"data",report},{"delay_ms",30}});
    displayFixture.results.insert("display.plan-rgb10", QJsonObject{{"status",64},{"delay_ms",30}});
    Settings settings(displayFixture);
    QVERIFY(settings.open("usb"));
    QTRY_VERIFY(!settings.busy());
    QVERIFY(settings.displayPlan().isEmpty());
    settings.requestDisplayPlan(9);
    QVERIFY(settings.displayPlan().isEmpty());
    settings.requestDisplayPlan(8);
    QCOMPARE(settings.displayPlan().value("depth").toInt(),8);
    QTRY_VERIFY(!settings.busy());
    const auto outputs=settings.displayPlan().value("outputs").toList();
    QCOMPARE(outputs.size(),1);
    const auto modes=outputs.first().toMap().value("modes").toList();
    QCOMPARE(modes.size(),2);
    QCOMPARE(modes.last().toMap().value("description").toString(),i18n("Requires display stream compression"));
    settings.requestDisplayPlan(10);
    QCOMPARE(settings.displayPlan().value("depth").toInt(),10);
    QTRY_VERIFY(!settings.busy());
    QCOMPARE(settings.displayPlan().value("error").toString(),
             i18n("The installed Uke Control backend does not provide display mode planning yet."));
    settings.close();
    QVERIFY(settings.displayPlan().isEmpty());
  }
  void storageReportKeepsPartitionOrderAndStaleState() {
    auto storageFixture = fixture;
    const auto report = QJsonDocument::fromJson(R"({"components":[{"data":{"blockdevices":[{"children":[
      {"name":"sda1","type":"part","partlabel":"boot_a"},
      {"name":"sda2","type":"part","partlabel":"userdata","fstype":"crypto_LUKS","size":1073741824,
       "children":[{"mountpoints":["/"]}]},
      {"name":"sda3","type":"part","partlabel":"linux2","fstype":"btrfs"}
    ]}]}}]})").object();
    storageFixture.results.insert("overview.storage", QJsonObject{{"data", report}, {"delay_ms", 30}});
    Settings settings(storageFixture);
    QVERIFY(settings.open("storage"));
    QTRY_VERIFY(!settings.busy());
    const auto rows = settings.linuxPartitions();
    QCOMPARE(rows.size(), 3);
    const auto root = rows[0].toMap();
    QCOMPARE(root.value("device").toString(), QStringLiteral("/dev/sda2"));
    QCOMPARE(root.value("filesystem").toString(), QStringLiteral("LUKS"));
    QVERIFY(root.value("root").toBool());
    QVERIFY(root.value("encrypted").toBool());
    QVERIFY(!settings.diskEncryption().value("supported").toBool());
    settings.convertRoot(false, QString(12, QChar(120)), true);
    QVERIFY(!settings.diskEncryption().value("busy").toBool());
    QVERIFY(!root.value("size").toString().isEmpty());
    QVERIFY(!root.value("stale").toBool());
    QCOMPARE(rows[1].toMap().value("device").toString(), QStringLiteral("/dev/sda1"));
    QCOMPARE(rows[2].toMap().value("device").toString(), QStringLiteral("/dev/sda3"));
    settings.refresh();
    QVERIFY(settings.busy());
    settings.stop();
    QVERIFY(settings.linuxPartitions().first().toMap().value("stale").toBool());
  }
  void ufsEventSamplePreservesCounterMeaning() {
    const auto report = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.hardware.ufs-events.sample.v1","read_only":true,
      "elapsed_ms":1003,"controllers":[{
        "delta_events":{"critical_health_events":0,"host_resets":null,"network":5,"extra":99},
        "unavailable_counters":["network"],"decreased_counters":["host_resets"]
      }]
    })").object();
    auto storageFixture = fixture;
    storageFixture.results.insert("hardware.ufs-events", QJsonObject{{"data", report}});
    Settings settings(storageFixture);
    settings.sampleUfsEvents();
    QVERIFY(settings.ufsEvents().isEmpty());
    QVERIFY(settings.open("storage"));
    QVERIFY(settings.ufsEvents().isEmpty());
    settings.sampleUfsEvents();
    const auto sample = settings.ufsEvents();
    QCOMPARE(sample.value("elapsed_ms").toInt(), 1003);
    const auto groups = sample.value("controllers").toList();
    QCOMPARE(groups.size(), 1);
    const auto group = groups.first().toMap();
    QCOMPARE(group.value("summary").toString(), i18n("%1 counters reported, %2 unavailable", 2, 13));
    const auto rows = group.value("rows").toList();
    QCOMPARE(rows.size(), 2);
    QCOMPARE(rows[0].toMap().value("title").toString(), i18n("Host resets"));
    QCOMPARE(rows[0].toMap().value("value").toString(), i18n("Counter reset or decreased"));
    QCOMPARE(rows[1].toMap().value("title").toString(), i18n("Critical health events"));
    QCOMPARE(rows[1].toMap().value("value").toString(), QLocale().toString(0));

    auto invalid = report;
    invalid.insert("read_only", false);
    storageFixture.results.insert("hardware.ufs-events", QJsonObject{{"data", invalid}});
    Settings invalidSettings(storageFixture);
    QVERIFY(invalidSettings.open("storage"));
    invalidSettings.sampleUfsEvents();
    QVERIFY(!invalidSettings.ufsEvents().value("message").toString().isEmpty());
    QVERIFY(!invalidSettings.ufsEvents().contains("controllers"));
  }
  void runtimePowerSampleUsesSelectedDeviceAndPreservesEvidence() {
    auto pmFixture = fixture;
    const auto report = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.hardware.runtime-pm.v1","read_only":true,
      "bus":"platform","device":"example.gpu,0",
      "state":{"runtime_status":"suspended"},
      "sample":{
        "elapsed_ms":1000,"final_state":{"runtime_status":"suspended","control":"auto"},
        "residency":{"active_ms":321,"suspended_ms":679,"counters_decreased":false},
        "transition_evidence":"opposite_residency"
      }
    })").object();
    pmFixture.results.insert("hardware.runtime-pm.example.gpu,0", QJsonObject{{"data", report}});
    Settings settings(pmFixture);
    const auto target = settings.runtimePowerTargets().first().toMap().value("device").toString();
    QCOMPARE(target, QStringLiteral("example.gpu,0"));
    settings.sampleRuntimePower(target);
    QVERIFY(settings.runtimePower().isEmpty());
    QVERIFY(settings.open("diagnostics"));
    settings.sampleRuntimePower("../device");
    QVERIFY(settings.runtimePower().isEmpty());
    settings.sampleRuntimePower(target);
    const auto view = settings.runtimePower();
    QCOMPARE(view.value("device").toString(), target);
    const auto rows = view.value("rows").toList();
    QCOMPARE(rows.size(), 7);
    QCOMPARE(rows[2].toMap().value("value").toString(), i18n("Suspended"));
    QCOMPARE(rows[3].toMap().value("value").toString(), i18n("Suspended"));
    QCOMPARE(rows[4].toMap().value("value").toString(), i18n("%1 ms", QLocale().toString(321)));
    QCOMPARE(rows[6].toMap().value("value").toString(), i18n("The device spent time in both states"));

    auto mismatched = report;
    mismatched.insert("device", "a-different-device");
    pmFixture.results.insert("hardware.runtime-pm.example.gpu,0", QJsonObject{{"data", mismatched}});
    Settings changed(pmFixture);
    QVERIFY(changed.open("diagnostics"));
    changed.sampleRuntimePower(target);
    QVERIFY(!changed.runtimePower().value("message").toString().isEmpty());
    QVERIFY(!changed.runtimePower().contains("rows"));
  }
  void localReportInspectorPreservesCollectionOutcomes() {
    const auto show = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.report.show.v1","partial":true,
      "collection":{"kernel_release":"7.3.7-22-unstable","elapsed_ms":140,"data_bytes":4096},
      "observed":{"usb_device_entries":3,"graphics_driver":"/home/private/device",
        "kwin_version":"6.7.2.leaktest","mesa_version":"leaktest","usb_interface_entries":"leaktest",
        "display_compression_policy":"leaktest","software_rendering":"leaktest","ssid":"leaktest"},
      "component_status":{"kernel":"collected","firmware.json":"failed","display-kms.json":"bounded",
        "leaktest":"failed"}
    })").object();
    const auto comparison = QJsonDocument::fromJson(R"({
      "schema":"org.uke.control.report.compare.v1","before_partial":true,"after_partial":false,
      "changes":[{"field":"usb_device_entries","before":2,"after":3},
                 {"field":"private_path","before":"some-private-key","after":"other-private-key"},
                 {"field":"graphics_driver","before":"leaktest","after":"qualcomm"}],
      "unavailable_fields":[{"field":"kwin_version","before":null,"after":"6.8.3"}],
      "collection_comparison":{"before_log_available":true,"after_log_available":true,
        "changes":[{"component":"firmware.json","before":"failed","after":"collected","change":"recovery"}],
        "missing_outcomes":[{"component":"hardware-variant.json","before":"not_recorded","after":"collected"}],
        "persistent_issues":[{"component":"journal-kde","status":"bounded"},
                             {"component":"leaktest","status":"bounded"}]}
    })").object();
    auto saved = fixture;
    saved.results["report.local.show"] = QJsonObject{{"data", show}};
    saved.results["report.local.compare"] = QJsonObject{{"data", comparison}};
    Settings settings(saved);
    const auto before = QStringLiteral("/tmp/earlier report");
    const auto after = QStringLiteral("/tmp/later report");
    settings.inspectLocalReport(before, {});
    QVERIFY(settings.localReport().isEmpty());
    QTemporaryDir exportDirectory;
    QVERIFY(exportDirectory.isValid());
    QFile summaryFile(exportDirectory.filePath("summary.txt"));
    QFile comparisonFile(exportDirectory.filePath("comparison.txt"));
    const auto exportUrl = QUrl::fromLocalFile(summaryFile.fileName());
    QVERIFY(!settings.saveLocalReportSummary(exportUrl));
    QVERIFY(settings.open("support"));
    QVERIFY(!settings.saveLocalReportSummary(exportUrl));
    QVERIFY(!summaryFile.exists());
    settings.inspectLocalReport(before, {});
    auto groups = settings.localReport().value("sections").toList();
    QCOMPARE(groups.size(), 3);
    QCOMPARE(groups[0].toMap().value("title").toString(), i18n("Report summary"));
    auto rows = groups[1].toMap().value("rows").toList();
    QCOMPARE(rows[0].toMap().value("value").toString(), i18n("Reached collection limit"));
    QCOMPARE(rows[1].toMap().value("value").toString(), i18n("Failed"));
    QVERIFY(!QJsonDocument::fromVariant(groups).toJson().contains("/home/private"));
    QVERIFY(!settings.saveLocalReportSummary(QUrl("https://example.invalid/summary.txt")));
    QVERIFY(!settings.saveLocalReportSummary(QUrl::fromLocalFile("relative.txt")));
    QVERIFY(!settings.saveLocalReportSummary(QUrl::fromLocalFile(exportDirectory.path())));
    QVERIFY(settings.copyLocalReportSummary());
    QVERIFY(settings.saveLocalReportSummary(exportUrl));
    QVERIFY(summaryFile.open(QIODevice::ReadOnly));
    const auto summaryBytes = summaryFile.readAll();
    QCOMPARE(QString::fromUtf8(summaryBytes), QGuiApplication::clipboard()->text() + QLatin1Char('\n'));
    QVERIFY(summaryBytes.contains("7.3.7-22-unstable"));
    QVERIFY(!summaryBytes.contains(i18n("Journal start").toUtf8()));
    QVERIFY(!summaryBytes.contains("/home/private"));
    QVERIFY(!summaryBytes.contains("leaktest"));
    const auto ownerOnly = QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ReadUser | QFileDevice::WriteUser;
    QCOMPARE(summaryFile.permissions(), ownerOnly);
    settings.inspectLocalReport(before, after);
    groups = settings.localReport().value("sections").toList();
    QCOMPARE(groups.size(), 6);
    QCOMPARE(groups[1].toMap().value("title").toString(), i18n("Collection changes"));
    rows = groups[1].toMap().value("rows").toList();
    QCOMPARE(rows.first().toMap().value("value").toString(),
             i18nc("before and after report", "%1 → %2", i18n("Failed"), i18n("Collected")));
    QVERIFY(!QJsonDocument::fromVariant(groups).toJson().contains("private-key"));
    QVERIFY(settings.copyLocalReportSummary());
    QVERIFY(settings.saveLocalReportSummary(QUrl::fromLocalFile(comparisonFile.fileName())));
    QVERIFY(comparisonFile.open(QIODevice::ReadOnly));
    const auto comparisonBytes = comparisonFile.readAll();
    QCOMPARE(QString::fromUtf8(comparisonBytes), QGuiApplication::clipboard()->text() + QLatin1Char('\n'));
    QCOMPARE(comparisonFile.permissions(), ownerOnly);
    QVERIFY(comparisonBytes.contains("firmware.json"));
    QVERIFY(!comparisonBytes.contains("private-key"));
    QVERIFY(!comparisonBytes.contains("leaktest"));
    QVERIFY(comparisonBytes.contains("qualcomm"));
    settings.inspectLocalReport(QStringLiteral("https://example.invalid/report"), after);
    QVERIFY(!settings.saveLocalReportSummary(exportUrl));
    QVERIFY(summaryFile.seek(0));
    QCOMPARE(summaryFile.readAll(), summaryBytes);
    QVERIFY(!settings.localReport().contains("sections"));
    QVERIFY(!settings.localReport().value("message").toString().isEmpty());
  }
  void localReportInspectorDisplaysOnlyValidJournalWindows() {
    const auto summarize = [&](qint64 untilUsec) {
      auto saved = fixture;
      const QJsonObject collection{{"started_unix_seconds", QJsonValue(qint64{1760000000})},
          {"journal_window", QJsonObject{{"since_unix_usec", QJsonValue(qint64{1759999988125000})},
                                         {"until_unix_usec", QJsonValue(untilUsec)}}}};
      const QJsonObject show{{"schema", "org.uke.control.report.show.v1"},
          {"partial", false}, {"collection", collection}};
      saved.results["report.local.show"] = QJsonObject{{"data", show}};
      Settings settings(saved);
      settings.open("support");
      settings.inspectLocalReport(QStringLiteral("/tmp/journal report"), {});
      return settings.copyLocalReportSummary() ? QGuiApplication::clipboard()->text() : QString{};
    };
    const auto recent = summarize(1760000000125000);
    const auto startLabel = i18n("Journal start");
    const auto endLabel = i18n("Journal end");
    QVERIFY(recent.contains(startLabel));
    QVERIFY(recent.contains(endLabel));
    QVERIFY(!recent.contains(QLocale().toString(QDateTime::fromMSecsSinceEpoch(1759999988125), QLocale::LongFormat)));
    QVERIFY(!recent.contains(QLocale().toString(QDateTime::fromMSecsSinceEpoch(1760000000125), QLocale::LongFormat)));
    QVERIFY(recent.contains(i18n("%1 ms", QLocale().toString(-12000))));
    QVERIFY(recent.contains(i18n("%1 ms", QLocale().toString(0))));
    const auto wrongDate = summarize(1760000001125000);
    QVERIFY(!wrongDate.isEmpty());
    QVERIFY(!wrongDate.contains(startLabel));
    QVERIFY(!wrongDate.contains(endLabel));
  }
  void kwinFallbackReportsOwnedProfilesWithoutFixtureWrites() {
    auto sample = fixture;
    const QJsonObject configured{{"schema", "org.uke.control.kwin-fallback.v1"},
        {"profile", "software-cursor"}, {"state", "configured"}, {"effect", "next_compositor_start"}};
    sample.results["kwin-fallback.status.software-cursor"] = QJsonObject{{"data", configured}};
    sample.results["kwin-fallback.status.buffer-age-off"] = QJsonObject{{"data", configured}};
    auto overlays = configured;
    overlays["profile"] = "overlays-off";
    sample.results["kwin-fallback.status.overlays-off"] = QJsonObject{{"data", overlays}};
    auto video = configured;
    video["profile"] = "video-scanout";
    video["state"] = "unconfigured";
    sample.results["kwin-fallback.status.video-scanout"] = QJsonObject{{"data", video}};
    Settings settings(sample);
    settings.runKwinFallback("software-cursor", "status");
    QVERIFY(settings.kwinFallback().isEmpty());
    QVERIFY(settings.open("display"));
    settings.runKwinFallback("software-cursor", "status");
    const auto state = settings.kwinFallback();
    QVERIFY(state.value("known").toBool());
    QVERIFY(state.value("configured").toBool());
    settings.runKwinFallback("software-cursor", "restore");
    settings.runKwinFallback("/tmp/unowned", "status");
    QCOMPARE(settings.kwinFallback(), state);
    settings.runKwinFallback("buffer-age-off", "status");
    QVERIFY(!settings.kwinFallback().value("known").toBool());
    QVERIFY(!settings.kwinFallback().value("message").toString().isEmpty());
    settings.runKwinFallback("overlays-off", "status");
    QVERIFY(settings.kwinFallback().value("known").toBool());
    QVERIFY(settings.kwinFallback().value("configured").toBool());
    settings.runKwinFallback("video-scanout", "status");
    QVERIFY(settings.kwinFallback().value("known").toBool());
    QVERIFY(!settings.kwinFallback().value("configured").toBool());
  }
  void remoteDesktopOnlyRecognisesVerifiedLoopback() {
    auto sample = fixture;
    sample.results["remote-desktop.status"] = QJsonObject{
      {"stdout", "Background KRDP share is listening on 127.0.0.1:13389.\n"},
    };
    Settings settings(sample);
    settings.runRemoteDesktop("status", 0);
    QVERIFY(settings.remoteDesktop().isEmpty());
    QVERIFY(settings.open("remote-desktop"));
    settings.runRemoteDesktop("status", 0);
    const auto state = settings.remoteDesktop();
    QVERIFY(state.value("known").toBool());
    QVERIFY(state.value("sharing").toBool());
    QCOMPARE(state.value("port").toInt(), 13389);
    settings.runRemoteDesktop("start", 30);
    settings.runRemoteDesktop("stop", 0);
    QCOMPARE(settings.remoteDesktop(), state);

    sample.results["remote-desktop.status"] = QJsonObject{
      {"stdout", "Background KRDP share is listening on 0.0.0.0:13389.\n"},
    };
    Settings unverified(sample);
    QVERIFY(unverified.open("remote-desktop"));
    unverified.runRemoteDesktop("status", 0);
    QVERIFY(!unverified.remoteDesktop().contains("port"));
  }
  void themedCatalogAndEveryRequest() {
    QVERIFY(themeIcons.names().size() >= 40);
    QSignalSpy changed(&themeIcons, &ThemeIcons::changed);
    themeIcons.refresh();
    QCOMPARE(changed.size(), 1);
    QVERIFY(QMetaObject::invokeMethod(KIconLoader::global(), "iconChanged",
                                      Q_ARG(int, int(KIconLoader::Small))));
    QCOMPARE(changed.size(), 2);
    QSet<QString> semanticIcons;
    Bridge bridge(fixture, false);
    for (const auto &entry : actions()) {
      const auto id = QString::fromStdString(entry.id);
      const auto icon = actionIcon(entry);
      semanticIcons.insert(icon);
      QVERIFY2(themeIcons.names().contains(icon), qPrintable(id + ": " + icon));
      QVERIFY2(!QIcon::fromTheme(themeIcons.names().value(icon).toString())
                    .pixmap(32, 32).isNull(), qPrintable(id));
      QVERIFY(bridge.openAction(id));
      QVERIFY(bridge.observation().isEmpty());
      QVERIFY(bridge.review().isEmpty());
      // Supply syntactically valid draft identifiers only. Fixture mode never
      // opens these paths, contacts hardware or launches a terminal.
      for (const auto &p : entry.parameters) {
        if (!p.initial.empty() || p.optional)
          continue;
        QString value;
        switch (p.kind) {
        case Kind::choice: value = QString::fromStdString(p.choices.front().value); break;
        case Kind::integer: value = QString::number(qulonglong(p.minimum)); break;
        case Kind::path: case Kind::absolute_path: value = "/tmp/uke-synthetic-test"; break;
        case Kind::interface: value = "eth0"; break;
        case Kind::usb_device: value = "1-1"; break;
        case Kind::input_device: value = "/dev/input/event0"; break;
        case Kind::partition_uuid: value = "12345678-abcd"; break;
        case Kind::color: value = "#102030"; break;
        case Kind::swap_size: value = "half"; break;
        case Kind::repository: value = "example/synthetic-test"; break;
        case Kind::identifier: value = "synthetic"; break;
        case Kind::clock_time: value = "07:30"; break;
        case Kind::sensor_source: value = "bus/iio/devices/iio:device4/in_illuminance_raw"; break;
        }
        bridge.setDraft(QString::fromStdString(p.id), value);
      }
      bridge.submit();
      QVERIFY2(bridge.message().isEmpty(), qPrintable(id + ": " + bridge.message()));
      if (entry.effect == Effect::read && entry.presentation == Presentation::capture) {
        QTRY_VERIFY_WITH_TIMEOUT(!bridge.observation().value("running").toBool(), 4000);
        QVERIFY2(!bridge.observation().isEmpty(), qPrintable(id));
        QVERIFY(bridge.review().isEmpty());
      } else {
        QVERIFY2(!bridge.review().isEmpty(), qPrintable(id));
        QVERIFY(bridge.review().value("blocked").toBool());
        QVERIFY(!bridge.confirmReview(true, bridge.review().value("token").toString()));
      }
    }
    QVERIFY(semanticIcons.size() >= 20);
    bridge.selectArea(6);
    QSet<QString> updates;
    for (const auto &group : bridge.groups())
      for (const auto &entry : group.toMap().value("entries").toList())
        updates.insert(entry.toMap().value("id").toString());
    for (const auto &id : {"channel.set", "channel.preview", "channel.status",
                           "update.preview", "update.apply"})
      QVERIFY(updates.contains(id));
  }
  void taskTaxonomyAndCatalogFilters() {
    Bridge bridge(fixture, false);
    QCOMPARE(bridge.areas().size(), 10);
    QSet<QString> areaIds;
    for (const auto &value : bridge.areas()) {
      const auto area = value.toMap();
      const auto index = area.value("index").toInt();
      QVERIFY(!area.value("description").toString().isEmpty());
      QVERIFY(!area.value("detail").toString().isEmpty());
      areaIds.insert(area.value("id").toString());
      bridge.selectArea(index);
      QVERIFY(!bridge.groups().isEmpty());
      for (const auto &groupValue : bridge.groups()) {
        const auto group = groupValue.toMap();
        QVERIFY(!group.value("description").toString().isEmpty());
        for (const auto &entryValue : group.value("entries").toList()) {
          const auto entry = entryValue.toMap();
          QVERIFY(!entry.value("role").toString().isEmpty());
          QVERIFY(!entry.value("access").toString().isEmpty());
          QCOMPARE(QString::fromStdString(action(entry.value("id").toString().toStdString()).id), entry.value("id").toString());
        }
      }
    }
    QCOMPARE(areaIds.size(), 10);
    QSet<QString> catalogIds;
    for (const auto &group : bridge.catalog(""))
      for (const auto &entry : group.toMap().value("entries").toList()) {
        const auto id = entry.toMap().value("id").toString();
        QVERIFY(!catalogIds.contains(id));
        catalogIds.insert(id);
      }
    QCOMPARE(catalogIds.size(), int(actions().size()));
    for (const auto &kind : {"read", "change", "files", "maintenance"}) {
      int count = 0;
      for (const auto &group : bridge.catalog("", -1, kind))
        for (const auto &entry : group.toMap().value("entries").toList()) {
          const auto &a = action(entry.toMap().value("id").toString().toStdString());
          if (QString(kind) == "read") QVERIFY(a.effect == Effect::read);
          if (QString(kind) == "maintenance") QVERIFY(a.effect == Effect::maintenance);
          if (QString(kind) == "files") QVERIFY(a.effect == Effect::local_file || a.effect == Effect::publish);
          if (QString(kind) == "change") QVERIFY(a.effect == Effect::device || a.effect == Effect::packages);
          ++count;
        }
      QVERIFY(count > 0);
    }
    QVERIFY(!bridge.search("şarj").isEmpty());
    QCOMPARE(bridge.search(" \tŞARJ  "), bridge.search("şarj"));
    bool batteryFound = false;
    for (const auto &entry : bridge.search("battery status"))
      if (entry.toMap().value("id").toString() == "battery.status") batteryFound = true;
    QVERIFY(batteryFound);
    bool chargeLimitFound = false;
    const auto chargeGroups = bridge.catalog("şarj", 1, "change");
    QCOMPARE(chargeGroups.size(), 1);
    for (const auto &entry : chargeGroups.first().toMap().value("entries").toList()) {
      const auto id = entry.toMap().value("id").toString();
      QVERIFY(id != "charge.status");
      chargeLimitFound |= id == "charge.limit";
    }
    QVERIFY(chargeLimitFound);
    QCOMPARE(bridge.areaForAction("overview.nfc"), 3);
    QCOMPARE(bridge.areaForAction("overview.camera"), 6);
    QCOMPARE(bridge.areaForAction("sensors.once"), 9);
    QCOMPARE(bridge.areaForAction("resize.prepare"), 8);
    QVERIFY(bridge.catalog("no-such-action-98765").isEmpty());
    const auto previous = bridge.section();
    bridge.selectArea(999);
    QCOMPARE(bridge.section(), previous);
  }
  void reviewedNightChargingUsesTheGuardedAction() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.openAction("charge.night"));
    QVERIFY(bridge.draftValues().value("mode").toString().isEmpty());
    bridge.setDraft("mode", "on");
    bridge.submit();
    QVERIFY(bridge.review().value("blocked").toBool());
    QVERIFY(!bridge.review().value("inApp").toBool());
    QVERIFY(bridge.review().value("command").toString().contains("night"));
    QVERIFY(!bridge.confirmReview(true,bridge.review().value("token").toString()));
  }
  void reviewedNightScheduleUsesTheSharedClockAndTerminalPolicy() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.openAction("charge.night-schedule"));
    const auto parameters = bridge.guide().value("parameters").toList();
    QCOMPARE(parameters.size(), 2);
    QCOMPARE(parameters.last().toMap().value("kind").toString(), QString("clock_time"));
    QVERIFY(bridge.draftValues().value("wake").toString().isEmpty());
    bridge.setDraft("mode", "on");
    bridge.setDraft("wake", "07:30");
    bridge.submit();
    QVERIFY(bridge.review().value("blocked").toBool());
    QVERIFY(!bridge.review().value("inApp").toBool());
    QVERIFY(bridge.review().value("command").toString().endsWith("'charge' 'night-schedule' 'on' '07:30'"));
    QVERIFY(!bridge.confirmReview(true, bridge.review().value("token").toString()));

    bridge.setDraft("mode", "off");
    QVERIFY(bridge.draftValues().value("wake").toString().isEmpty());
    bridge.submit();
    QVERIFY(bridge.review().value("command").toString().endsWith("'charge' 'night-schedule' 'off'"));
    QCOMPARE(bridge.review().value("values").toList().size(), 1);
  }
  void nightScheduleTelemetryToleratesOlderOrUnavailableCore() {
    auto source = fixture;
    source.results.insert("charge.night-status", QJsonObject{{"status", 64}});
    Settings old(source);
    QVERIFY(old.open("charging"));
    QTRY_VERIFY_WITH_TIMEOUT(!old.busy(), 5000);
    QVERIFY(old.nightChargingSchedule().isEmpty());

    const auto status = [](bool available, QJsonValue enabled, QJsonValue active) {
        return QJsonObject{{"data", QJsonObject{{"schema_version", 1}, {"kind", "uke_charge_night_schedule"},
          {"available", available}, {"enabled", enabled}, {"active", active}}}};
    };
    source.results.insert("charge.night-status", status(false, QJsonValue::Null, QJsonValue::Null));
    Settings unavailable(source);
    QVERIFY(unavailable.open("charging"));
    QTRY_VERIFY_WITH_TIMEOUT(!unavailable.busy(), 5000);
    const auto missing = unavailable.nightChargingSchedule();
    QVERIFY(missing.value("reported").toBool());
    QCOMPARE(missing.value("available").toBool(), false);
    QVERIFY(!missing.value("enabled").isValid());

    source.results.insert("charge.night-status", status(true, true, false));
    Settings scheduled(source);
    QVERIFY(scheduled.open("charging"));
    QTRY_VERIFY_WITH_TIMEOUT(!scheduled.busy(), 5000);
    const auto enrolled = scheduled.nightChargingSchedule();
    QVERIFY(enrolled.value("available").toBool());
    QVERIFY(enrolled.value("enabled").toBool());
    QVERIFY(enrolled.value("active").isValid());
    QCOMPARE(enrolled.value("active").toBool(), false);
  }
  void observationContextAndDraftReset() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.openAction("charge.mode"));
    bridge.readRelated("preview");
    QTRY_VERIFY(!bridge.observation().value("running").toBool());
    QCOMPARE(bridge.observation().value("origin").toString(), QString("preview"));
    QVERIFY(!bridge.observation().value("stale").toBool());
    bridge.setDraft("mode", "firmware");
    QVERIFY(bridge.observation().value("stale").toBool());
    bridge.refresh();
    QTRY_VERIFY(!bridge.observation().value("running").toBool());
    QVERIFY(!bridge.observation().value("stale").toBool());
    const auto options = bridge.observation().value("options").toList();
    QCOMPARE(options.size(), 1);
    QCOMPARE(options.first().toMap().value("value").toString(), QString("Firmware policy"));
    bridge.setDraft("mode", "not-a-mode");
    bridge.refresh();
    QVERIFY(bridge.messageError());
    QVERIFY(bridge.observation().value("stale").toBool());
    bridge.resetDraft();
    QVERIFY(bridge.message().isEmpty());
    const auto parameters = bridge.guide().value("parameters").toList();
    QCOMPARE(parameters.first().toMap().value("value").toString(), QString("hold70-80"));
    bridge.readRelated("inspect");
    QCOMPARE(bridge.observation().value("origin").toString(), QString("inspect"));
    bridge.setDraft("mode", "firmware");
    QVERIFY(!bridge.observation().value("stale").toBool());
    bridge.cancelRead();
    bridge.leaveGuide();
    QVERIFY(bridge.observation().isEmpty());
  }
  void chargingContractRows() {
    const QJsonObject contract{
        {"available",true},{"fixed_supply_decoded",true},{"source","ucsi_firmware_cache"},
        {"electrical_measurement",false},{"voltage_uv",9000000},{"operating_current_ua",2000000},
        {"contract_operating_power_uw",18000000}
    };
    const auto rows = [](const QJsonObject &pd) {
      return informationRows("battery.protocol", QJsonObject{{"pd_contract",pd}});
    };
    const auto valid=rows(contract);
    QCOMPARE(valid.size(),5);
    QCOMPARE(valid[3].toMap().value("key").toString(),QString("pd-operating-point"));
    QCOMPARE(valid[4].toMap().value("value").toString(),QLocale().toString(18.0,'f',2)+" W");
    for (const auto &field : {"available","fixed_supply_decoded","source","electrical_measurement",
                             "voltage_uv","operating_current_ua","contract_operating_power_uw"}) {
      auto incomplete=contract;
      incomplete.remove(field);
      QCOMPARE(rows(incomplete).size(),3);
    }
    auto inconsistent=contract;
    inconsistent["contract_operating_power_uw"]=65000000;
    QCOMPARE(rows(inconsistent).size(),3);
    auto measurement=contract;
    measurement["electrical_measurement"]=true;
    QCOMPARE(rows(measurement).size(),3);
  }
  void topicFactsAndHistoryContract() {
    const auto history=normaliseHistory({QVariantList{200,80.,2},QVariantList{100,90.,2},QVariantList{150,0.,0},QVariantList{200,0.,0},QVariantList{220,0.,2},QVariantList{4000,40.,2}},1,3600);
    QVERIFY(history.value("available").toBool());
    QCOMPARE(history.value("points").toInt(),3);
    QCOMPARE(history.value("gaps").toInt(),2);
    QCOMPARE(history.value("segments").toList().size(),3);
    QCOMPARE(history.value("segments").toList().last().toList().first().toMap().value("value").toDouble(),0.);
    QVERIFY(!normaliseHistory({QVariantList{100,0.,0},QVariantList{110,-1.,2}},1,3600).value("available").toBool());
    QVERIFY(!normaliseHistory({},3600,1).value("available").toBool());
    QJsonObject readings{{"battery.capacity",QJsonObject{{"value",0},{"unit","percent"},{"errno",0}}},
                         {"battery.current_now",QJsonObject{{"value",-250000},{"unit","uA_positive_into_battery"},{"errno",0}}}};
    auto data=QJsonObject{{"provider_verified",true},{"snapshot_coherent",true},{"readings",readings}};
    auto rows=informationRows("battery.status",data);
    QCOMPARE(rows.first().toMap().value("value").toString(),QString("0 %"));
    QCOMPARE(rows.first().toMap().value("progress").toDouble(),0.);
    QVERIFY(rows[3].toMap().value("value").toString().startsWith("-250"));
    data["provider_verified"]=false;
    rows=informationRows("battery.status",data);
    QCOMPARE(rows.first().toMap().value("progress").toDouble(),-1.);
    QVERIFY(!rows.first().toMap().value("value").toString().startsWith("0"));
    Bridge bridge(fixture,false);
    auto *settings=qobject_cast<Settings *>(bridge.settings());
    QVERIFY(settings);
    QVERIFY(settings->choices("interface").isEmpty());
    QCOMPARE(settings->topics(1).size(),1);
    QVERIFY(!settings->topics(-1,"pil").isEmpty());
    QVERIFY(!settings->topics(-1,"charge.mode").isEmpty());
    QVERIFY(!settings->open("unknown-topic"));
    QVERIFY(settings->open("charging"));
    settings->stop();
    QVERIFY(!settings->busy());
    QTest::qWait(100);
    QVERIFY(!settings->busy());
    QVERIFY(bridge.openAction("flashlight.level"));
    QCOMPARE(bridge.guide().value("parameters").toList().first().toMap().value("choices").toList().size(),3);
  }
  void enabledCoprChannel() {
    auto sample=fixture;
    const auto channelReport=[](QJsonValue selected, QJsonArray repos) {
      return QJsonObject{{"data",QJsonObject{{"schema","org.uke.control.channel.v1"},
        {"selected",selected},{"repositories",repos}}}};
    };
    sample.results["channel.status"]=channelReport("dev",{
        coprRepository("uke-linux-dev"),coprRepository("uke-selected",false)});
    Settings freshChoice(sample);
    QVERIFY(freshChoice.open("updates"));
    QTRY_VERIFY(!freshChoice.busy());
    QCOMPARE(freshChoice.updateChannel().value("active").toString(),QString("dev"));
    for (const auto &id : {"channel.set", "channel.preview"}) {
      const auto choices = freshChoice.actionChoices(id, "channel");
      QCOMPARE(choices.size(), 2);
      QCOMPARE(choices[0].toMap().value("value").toString(), QString("stable"));
      QCOMPARE(choices[1].toMap().value("value").toString(), QString("dev"));
    }
    QVERIFY(freshChoice.updateChannel().value("ready").toBool());

    sample.results["channel.status"]=channelReport(QJsonValue::Null,{
        coprRepository("uke-linux-test"),coprRepository("uke-linux")});
    Settings multiple(sample);
    QVERIFY(multiple.open("updates"));
    QTRY_VERIFY(!multiple.busy());
    QVERIFY(multiple.updateChannel().value("multiple").toBool());
    QVERIFY(multiple.updateChannel().value("active").toString().isEmpty());

    sample.results["channel.status"]=channelReport("stable",{coprRepository("uke-selected",false)});
    Settings disabled(sample);
    QVERIFY(disabled.open("updates"));
    QTRY_VERIFY(!disabled.busy());
    QVERIFY(disabled.updateChannel().value("known").toBool());
    QVERIFY(!disabled.updateChannel().value("ready").toBool());
  }
  void chargingThresholdReadback() {
    const QJsonObject reply{
        {"schema_version",1},{"kind","uke_charge_control"},{"operation","threshold_apply"},
        {"applied",true},{"configuration_readback_verified",true},{"reported_feature_enabled",true},
        {"start_percent",71},{"end_percent",81}};
    QVERIFY(Settings::verifiedChargingThresholds(reply,71,81));
    QVERIFY(!Settings::verifiedChargingThresholds(reply,71,80));
    for (const auto &key : { "applied", "configuration_readback_verified", "reported_feature_enabled" }) {
      auto invalid = reply;
      invalid[key] = false;
      QVERIFY(!Settings::verifiedChargingThresholds(invalid,71,81));
    }
    auto incomplete = reply;
    incomplete.remove("end_percent");
    QVERIFY(!Settings::verifiedChargingThresholds(incomplete,71,81));
    auto unrelated = reply;
    unrelated["operation"] = "metadata_only";
    QVERIFY(!Settings::verifiedChargingThresholds(unrelated,71,81));
    Settings simulated(fixture);
    QVERIFY(!simulated.applyChargingThresholds("71","81"));
  }
  void ndefWebLinksRequireReview() {
    QDesktopServices::setUrlHandler(QStringLiteral("https"), this, "captureNfcUrl");
    const auto restoreHandler = qScopeGuard([] { QDesktopServices::unsetUrlHandler(QStringLiteral("https")); });
    openedNfcUrls.clear();

    QNdefNfcUriRecord web;
    web.setPayload(QByteArray(1, '\x04') + "example.net/a%20b?c=d#note");
    QNdefNfcUriRecord file;
    file.setUri(QUrl(QStringLiteral("file:///private/example")));
    QNdefNfcUriRecord mail;
    mail.setUri(QUrl(QStringLiteral("mailto:someone@example.net")));
    QNdefNfcUriRecord credentials;
    credentials.setPayload(QByteArray(1, '\x04') + "name:secret@example.net");
    QNdefNfcUriRecord malformed;
    malformed.setPayload(QByteArray(1, '\x04') + "example.net/a%ZZ");
    QNdefNfcUriRecord controls;
    controls.setPayload(QByteArray(1, '\x04') + "example.net/a\nb");
    QNdefNfcUriRecord relative;
    relative.setPayload(QByteArray(1, '\0') + "//example.net");
    QNdefNfcUriRecord oversized;
    oversized.setPayload(QByteArray(1, '\x04') + "example.net/" + QByteArray(2048, 'a'));
    QNdefNfcTextRecord text;
    text.setText(QStringLiteral("https://example.net/"));
    QNdefMessage message;
    message << web << file << mail << credentials << malformed << controls << relative << oversized << text;

    NfcReader reader(false);
    reader.completeRead(message);
    QCOMPARE(reader.report().value("records").toList().size(), 9);
    reader.confirmWebLink();
    QVERIFY(openedNfcUrls.isEmpty());
    for (const int index : {-1, 1, 2, 3, 4, 5, 6, 7, 8, 9})
      QVERIFY(!reader.reviewWebLink(index));
    QVERIFY(reader.reviewWebLink(0));
    const QByteArray reviewed("https://example.net/a%20b?c=d#note");
    QCOMPARE(reader.report().value("webLinkToConfirm").toString().toLatin1(), reviewed);
    QVERIFY(openedNfcUrls.isEmpty());
    reader.cancelWebLink();
    reader.confirmWebLink();
    QVERIFY(openedNfcUrls.isEmpty());

    QVERIFY(reader.reviewWebLink(0));
    reader.completeRead(message);
    reader.confirmWebLink();
    QVERIFY(openedNfcUrls.isEmpty());
    QVERIFY(reader.reviewWebLink(0));
    reader.confirmWebLink();
    reader.confirmWebLink();
    QCOMPARE(openedNfcUrls.size(), 1);
    QCOMPARE(openedNfcUrls.constFirst().toEncoded(), reviewed);
    QVERIFY(reader.reviewWebLink(0));
    reader.clear();
    reader.confirmWebLink();
    QCOMPARE(openedNfcUrls.size(), 1);

    NfcReader simulation(true);
    simulation.completeRead(message);
    QVERIFY(!simulation.reviewWebLink(0));
    NfcReader restricted(false, nullptr, true);
    restricted.completeRead(message);
    QVERIFY(!restricted.reviewWebLink(0));
  }

  void ndefCopiesOnlyCurrentDisplayedContent() {
    auto *clipboard = QGuiApplication::clipboard();
    QVERIFY(clipboard);
    clipboard->setText(QStringLiteral("original clipboard"));
    const auto clearClipboard = qScopeGuard([clipboard] { clipboard->clear(); });

    QNdefNfcTextRecord text;
    text.setText(QStringLiteral("<b>Türkçe not</b>\nSatır\u202e"));
    QNdefNfcTextRecord longText;
    longText.setEncoding(QNdefNfcTextRecord::Utf8);
    longText.setText(QString(2050, u'x'));
    QNdefNfcUriRecord web;
    web.setPayload(QByteArray(1, '\x04') + "example.net/notes%20here");
    QNdefNfcUriRecord file;
    file.setUri(QUrl(QStringLiteral("file:///private/example")));
    QNdefMessage message;
    message << text << longText << web << file;

    NfcReader reader(false);
    reader.completeRead(message);
    QCOMPARE(clipboard->text(), QStringLiteral("original clipboard"));
    QVERIFY(!reader.copyReviewedWebLink());
    QVERIFY(!reader.copyRecordText(-1, {}));
    const QString shown = QStringLiteral("<b>Türkçe not</b>\nSatır\\u202e");
    QVERIFY(!reader.copyRecordText(0, QStringLiteral("stale selection")));
    QVERIFY(!reader.copyRecordText(1, QString(2048, u'x')));
    QVERIFY(!reader.copyRecordText(3, QStringLiteral("file:///private/example")));
    QVERIFY(reader.copyRecordText(0, shown));
    QCOMPARE(clipboard->text(), shown);
    QVERIFY(!clipboard->mimeData()->hasHtml());
    QVERIFY(reader.report().value("copied").toBool());

    QVERIFY(reader.reviewWebLink(2));
    reader.cancelWebLink();
    QVERIFY(!reader.copyReviewedWebLink());
    QCOMPARE(clipboard->text(), shown);
    QVERIFY(reader.reviewWebLink(2));
    reader.completeRead(message);
    QVERIFY(!reader.report().value("copied").toBool());
    QVERIFY(!reader.copyReviewedWebLink());
    QVERIFY(reader.reviewWebLink(2));
    QVERIFY(reader.copyReviewedWebLink());
    QCOMPARE(clipboard->text(), QStringLiteral("https://example.net/notes%20here"));
    QVERIFY(!reader.copyReviewedWebLink());
    reader.clear();
    QVERIFY(!reader.report().value("copied").toBool());
    QVERIFY(!reader.copyRecordText(0, shown));

    NfcReader simulated(true);
    simulated.completeRead(message);
    QVERIFY(!simulated.copyRecordText(0, shown));
    NfcReader restricted(false, nullptr, true);
    restricted.completeRead(message);
    QVERIFY(!restricted.copyRecordText(0, shown));
    QCOMPARE(clipboard->text(), QStringLiteral("https://example.net/notes%20here"));
  }

  void kernelInformationAndNdef() {
    const QJsonObject dock{{"kernel_managed",true},{"ports",QJsonArray{QJsonObject{{"name","port0"},{"data_role","[host] device"},{"power_role","source [sink]"},{"partner",true}}}},
      {"devices",QJsonArray{QJsonObject{{"name","2-1"},{"product","USB hub"},{"speed","5000"},{"version","3.20"}}}},
      {"networks",QJsonArray{QJsonObject{{"name","en-test"},{"speed","1000"},{"statistics/rx_bytes","4096"}}}},
      {"displays",QJsonArray{QJsonObject{{"name","card2-DP-1"},{"status","connected"},{"modes","2560x1440\n1920x1080"}}}}};
    const auto sections=kernelInformationSections("kernel.dock",dock);
    QCOMPARE(sections.size(),5);
    const auto port=sections.first().toMap().value("rows").toList();
    QCOMPARE(port[1].toMap().value("value").toString(),QString("host"));
    QCOMPARE(port[2].toMap().value("value").toString(),QString("sink"));
    QVERIFY(sections[2].toMap().value("rows").toList()[1].toMap().value("value").toString().contains("5 Gbit/s"));
    // An unqualified profile must not hide successfully read firmware settings
    // or turn a disabled cap into a claim of physical cutoff.
    const auto charging=kernelInformationSections("kernel.charging",QJsonObject{
      {"settings",QJsonObject{{"firmware_get_complete",true},{"exit_status",0},{"reported_enabled",false},{"reported_start_percent",70},{"reported_end_percent",80}}},
      {"admission",QJsonObject{{"reason","control_profile_unqualified"},{"threshold_admission_ready",false}}}});
    QCOMPARE(charging.size(),2);
    QVERIFY(charging.first().toMap().value("rows").toList()[3].toMap().value("value").toString().contains("80"));
    const auto observations=kernelInformationSections("kernel.charging-observations",QJsonObject{
      {"available",true},{"cc_short_latched",false},{"pack_authenticated",true},{"connector_temperature_mc",24024}});
    QCOMPARE(observations.size(),2);
    QVERIFY(!observations.last().toMap().value("nightModeAvailable").toBool());
    const auto night=kernelInformationSections("kernel.charging-observations",QJsonObject{
      {"available",true},{"night_charging_enabled",false},{"night_mode_available",true}});
    QVERIFY(night.last().toMap().value("nightModeAvailable").toBool());
    const auto protectionRows=observations.first().toMap().value("rows").toList();
    QCOMPARE(protectionRows.first().toMap().value("value").toString(),QString("Clear"));
    QCOMPARE(protectionRows.last().toMap().value("title").toString(), QString("USB-C liquid detection"));
    QCOMPARE(protectionRows.last().toMap().value("value").toString(), QString("Not reported"));
    const auto liquidDetection = [](const char *state) {
      const auto sections = kernelInformationSections("kernel.charging-observations", QJsonObject{
          {"available", true}, {"usb_liquid_detection", state}});
      return sections.first().toMap().value("rows").toList().last().toMap().value("value").toString();
    };
    QCOMPARE(liquidDetection("firmware_disabled"), QString("Disabled by firmware"));
    QCOMPARE(liquidDetection("enabled"), QString("Enabled"));
    QCOMPARE(liquidDetection("wet"), QString("Moisture reported"));
    QCOMPARE(liquidDetection("latched"), QString("Moisture protection latched"));
    QCOMPARE(liquidDetection("unknown-code"), QString("Not reported"));
    QVERIFY(protectionRows[2].toMap().value("value").toString().endsWith(" °C"));
    const auto modeRows=observations.last().toMap().value("rows").toList();
    QCOMPARE(modeRows.first().toMap().value("value").toString(),QString("Not reported"));
    QCOMPARE(modeRows.size(),1);
    const auto pump=kernelInformationSections("kernel.charging-observations",QJsonObject{
      {"available",true},{"charge_pump_primary_ibus_raw",724},{"charge_pump_secondary_ibus_raw",0},
      {"charge_pump_vbus_raw",5166}});
    const auto pumpRows=pump.last().toMap().value("rows").toList();
    QCOMPARE(pumpRows.size(),4);
    QCOMPARE(pumpRows[1].toMap().value("value").toString(),QString("724"));
    QCOMPARE(pumpRows[2].toMap().value("value").toString(),QString("0"));
    QCOMPARE(pumpRows[3].toMap().value("value").toString(),QString("5166"));
    const auto detachedPump=kernelInformationSections("kernel.charging-observations", QJsonObject{
      {"available",true},{"night_charging_enabled",true},{"night_mode_available",true},
      {"charge_pump_primary_ibus_raw",724},{"charge_pump_vbus_raw",5166},{"reported_hvdcp_type","hvdcp3p5"}}, false);
    const auto detachedMode=detachedPump.last().toMap();
    QCOMPARE(detachedMode.value("rows").toList().size(),1);
    QCOMPARE(detachedMode.value("rows").toList().first().toMap().value("value").toString(),QString("Enabled"));
    QVERIFY(detachedMode.value("nightModeAvailable").toBool());
    const auto qc=kernelInformationSections("kernel.charging-observations",QJsonObject{
      {"available",true},{"reported_hvdcp_type","hvdcp3p5"}});
    QCOMPARE(qc.last().toMap().value("rows").toList().last().toMap().value("value").toString(),
             QString("HVDCP 3.5"));
    auto rich=fixture;rich.results["kernel.charging"]=QJsonObject{{"data",QJsonObject{{"admission",QJsonObject{{"threshold_admission_ready",false},{"reason","control_profile_unqualified"}}}}}};
    Settings settings(rich);QVERIFY(settings.open("charging"));QTRY_VERIFY(!settings.busy());
    QVERIFY(!settings.topic().value("canApply").toBool());
    QVERIFY(settings.topic().value("changes").toList().size()>=2);
    rich.results["kernel.dock"]=QJsonObject{{"data",dock}};
    Bridge roleBridge(rich,false);auto *roleSettings=qobject_cast<Settings *>(roleBridge.settings());
    QVERIFY(roleSettings->open("usb"));QTRY_VERIFY(!roleSettings->busy());
    QVERIFY(roleBridge.openAction("usb.role"));QCOMPARE(roleBridge.draftValues().value("role").toString(),QString("host"));
    NfcReader reader(true);reader.start();reader.startService();QVERIFY(!reader.report().value("busy").toBool());reader.clear();
    NfcReader restricted(false,nullptr,true);restricted.startService();QVERIFY(!restricted.report().value("busy").toBool());
    QNdefNfcTextRecord record;record.setText("<script>alert(1)</script>");
    QNdefNfcUriRecord uri;uri.setUri(QUrl("file:///private/example"));
    QNdefMessage message;message<<record<<uri;
    const auto rows=ndefRows(message);QCOMPARE(rows.size(),2);
    QCOMPARE(rows[0].toMap().value("value").toString(),QString("<script>alert(1)</script>"));
    QVERIFY(rows[1].toMap().value("title").toString().contains("display only"));
    QNdefNfcTextRecord wide;wide.setText(QStringLiteral("ışık"));wide.setEncoding(QNdefNfcTextRecord::Utf16);
    QNdefNfcTextRecord malformed;malformed.setPayload(QByteArray("\x03tr",3));
    message.clear();message<<malformed<<wide;
    const auto decoded=ndefRows(message);QCOMPARE(decoded.size(),1);
    QCOMPARE(decoded.first().toMap().value("value").toString(),QStringLiteral("ışık"));
    QNdefRecord oversized;oversized.setPayload(QByteArray(5000,'x'));message.clear();message<<oversized;
    QCOMPARE(ndefRows(message).size(),1);
    QVERIFY(ndefRows(message).first().toMap().value("title").toString().contains("limit"));
  }
  void waydroidPagePreservesDataAndBlocksSimulationWrites() {
    auto sample = fixture;
    sample.results["waydroid.installer"] = QJsonObject{{"ready", false}, {"initialized", false},
        {"variant", ""}, {"kernel_ready", true}, {"busy", false}, {"phase", "idle"}, {"progress", -1}};
    Bridge bridge(sample, false);
    QStringList warnings;
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend", &bridge);
    engine.rootContext()->setContextProperty("themeIcons", &themeIcons);
    engine.rootContext()->setContextProperty("styleNotice", QString());
    connect(&engine, &QQmlEngine::warnings, this, [&](const QList<QQmlError> &errors) {
      for (const auto &error : errors) warnings << error.toString();
    });
    engine.loadFromModule("org.uke.ControlQtTest", "Main");
    QVERIFY2(!engine.rootObjects().isEmpty(), qPrintable(warnings.join('\n')));
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(window); window->resize(480, 800); window->show();
    QVERIFY(QMetaObject::invokeMethod(window, "openWaydroid"));
    QQuickItem *page = nullptr;
    QTRY_VERIFY((page = visualItem(window->contentItem(), "waydroidPage")));
    auto *manager = qobject_cast<WaydroidManager *>(bridge.waydroid());
    QVERIFY(manager); QVERIFY(manager->blocked());
    auto *install = visualItem(window->contentItem(), "installWaydroid");
    QVERIFY(install); QVERIFY(!install->isEnabled());
    QVERIFY(page->setProperty("selectedEdition", "VANILLA"));
    manager->refresh(); QCoreApplication::processEvents();
    QCOMPARE(page->property("selectedEdition").toString(), QString("VANILLA"));
    QVERIFY(!manager->install("VANILLA"));
    QVERIFY(!manager->launch());
    snapshot(window, "waydroid-installer");
    QCOMPARE(page->window(), window);
    QVERIFY2(warnings.isEmpty(), qPrintable(warnings.join('\n')));
  }
  void qmlSettingsTopics() {
    auto rich=fixture;
    rich.results["manager.sample"]=QJsonObject{{"data",managerSample()}};
    rich.results["sensors.once"]=QJsonObject{{"data",managerSensors()}};
    for(const auto &t:settingTopics())for(const auto &id:t.reads)
      if(!rich.results.contains(id))rich.results[id]=QJsonObject{{"data",QJsonObject{{"available",true},{"status","Synthetic reported state"}}}};
    auto battery=QJsonObject{{"provider_verified",true},{"snapshot_coherent",true},
      {"readings",QJsonObject{{"battery.capacity",QJsonObject{{"value",72},{"unit","percent"},{"errno",0}}}}},
      {"history_end",10000},{"history",QJsonArray{QJsonArray{1000,80,2},QJsonArray{1300,78,2},QJsonArray{1400,0,0},QJsonArray{1600,77,2},QJsonArray{1900,76,2}}}};
    rich.results["battery.status"]=QJsonObject{{"data",battery}};
    rich.results["battery.protocol"]=QJsonObject{{"data",QJsonObject{
      {"schema","org.uke.control.battery.v1"},{"pd_contract",QJsonObject{
        {"available",true},{"fixed_supply_decoded",true},{"source","ucsi_firmware_cache"},
        {"electrical_measurement",false},{"voltage_uv",9000000},{"operating_current_ua",2000000},
        {"contract_operating_power_uw",18000000}
      }}
    }}};
    rich.results["kernel.charging"]=QJsonObject{{"data",QJsonObject{
      {"schema","org.uke.qt.kernel-information.v1"},{"data",QJsonObject{
        {"settings",QJsonObject{{"firmware_get_complete",true},{"exit_status",0},{"reported_enabled",true},{"reported_start_percent",70},{"reported_end_percent",80}}},
        {"admission",QJsonObject{{"threshold_admission_ready",true}}}
      }}
    }}};
    rich.results["kernel.charging-observations"]=QJsonObject{{"data",QJsonObject{
      {"schema","org.uke.qt.kernel-information.v1"},{"data",QJsonObject{
        {"available",true},{"cc_short_latched",false},{"pack_authenticated",true},
        {"night_charging_enabled",false},{"night_mode_available",true}
      }}
    }}};
    rich.results["charge.night-status"]=QJsonObject{{"data",QJsonObject{
        {"schema_version",1},{"kind","uke_charge_night_schedule"},
        {"available",true},{"enabled",true},{"active",true}
    }}};
    rich.results["battery.cells"]=QJsonObject{{"data",QJsonObject{{"provider_verified",true},{"snapshot_coherent",true}}}};
    rich.results["flashlight.status"]=QJsonObject{{"data",QJsonObject{{"schema","org.uke.control.lights.v1"},
      {"flashlight",QJsonObject{{"available",true},{"on",false},{"requested_percent",50},{"brightness_step_percent",50}}}}}};
    rich.results["channel.status"]=QJsonObject{{"data",QJsonObject{{"schema","org.uke.control.channel.v1"},
        {"selected","stable"},{"repositories",QJsonArray{coprRepository("uke-linux")}}}}};
    const QJsonObject identity{
        {"board","POCO Pad X1"},{"processor","Snapdragon 7+ Gen 3"},{"ram_type","LPDDR5X"}};
    QJsonArray cameras{QJsonObject{{"name","Camera A"}},QJsonObject{{"name","Camera B"}}};
    for (int i=1;i<=16;++i)
        cameras.append(QJsonObject{{"name",QString("Additional camera device %1").arg(i)}});
    const QJsonObject hardware{{"identity",identity},{"media",QJsonObject{{"devices",cameras}}}};
    rich.results["hardware.status"]=QJsonObject{{"data",hardware}};
    rich.results["report.local.show"]=QJsonObject{{"data", QJsonObject{
      {"schema","org.uke.control.report.show.v1"},{"partial",true},{"collection",QJsonObject{}}}}};
    rich.results["report.local.compare"]=QJsonObject{{"data", QJsonObject{
      {"schema","org.uke.control.report.compare.v1"},{"before_partial",true},{"after_partial",false},
      {"changes",QJsonArray{}}}}};
    Bridge bridge(rich,false);
    QStringList warnings;
    QQmlApplicationEngine engine;KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend",&bridge);
    engine.rootContext()->setContextProperty("themeIcons",&themeIcons);
    engine.rootContext()->setContextProperty("styleNotice",QString());
    connect(&engine,&QQmlEngine::warnings,this,[&](const QList<QQmlError> &errors){for(const auto &e:errors)warnings<<e.toString();});
    engine.loadFromModule("org.uke.ControlQtTest","Main");
    QVERIFY2(!engine.rootObjects().isEmpty(),qPrintable(warnings.join('\n')));
    auto *window=qobject_cast<QQuickWindow *>(engine.rootObjects().first());QVERIFY(window);
    window->resize(480,800);window->show();window->requestActivate();
    QTRY_VERIFY(window->isActive());
    auto *settings=qobject_cast<Settings *>(bridge.settings());
    // The visual category is independent of the SDK's action area.
    // In particular, opening area 5 immediately pushes the storage page.
    const QHash<QString,int> moved{
        {"face-unlock",12}, {"memory",9}, {"local-ai",11}, {"fex-apps",11},
        {"kernel",6}, {"system-errors",7}, {"recovery",7}, {"diagnostics",7}};
    for(const auto &topic:settingTopics()) {
      const int category = moved.value(topic.id, topic.area);
      QVERIFY(QMetaObject::invokeMethod(window,"showArea",Q_ARG(QVariant,category)));
      if(topic.id!="charging" && topic.id!="storage")
        QVERIFY(QMetaObject::invokeMethod(window,"openTopic",Q_ARG(QVariant,topic.id)));
      QTRY_VERIFY_WITH_TIMEOUT(!settings->busy(),5000);
      QTRY_COMPARE(window->property("selectedArea").toInt(),category);
      QQuickItem *page=nullptr;
      QTRY_VERIFY((page=visualItem(window->contentItem(),"topicPage")) &&
                  page->property("topicId").toString()==topic.id);
      QCOMPARE(page->property("topicId").toString(),topic.id);
      QVERIFY(bridge.review().isEmpty());
      if(topic.id=="charging") {
        QTRY_VERIFY(visualItem(page,"nightChargingSchedule"));
        QTRY_VERIFY(visualItem(page,"configureNightChargingSchedule"));
        QTRY_VERIFY(visualItem(page,"disableNightChargingSchedule"));
        auto *scheduleStatus = visualItem(page,"nightChargingScheduleStatus");
        QVERIFY(scheduleStatus);
        QCOMPARE(scheduleStatus->property("text").toString(), i18n("The schedule is enabled and running."));
        QTRY_VERIFY(visualItem(page,"informationCard_charging-protection"));
        QTRY_VERIFY(visualItem(page,"informationCard_charging-firmware-mode"));
        QTRY_VERIFY(visualItem(page,"reviewNightCharging")
                    && visualItem(page,"reviewNightCharging")->isVisible());
        settings->loadHistory();QVERIFY(settings->history().value("available").toBool());
        const auto findCard = [&] { return visualItem(window->contentItem(),"informationCard_battery.status"); };
        QQuickItem *card = nullptr;
        QTRY_VERIFY((card = findCard()));
        auto *primary = visualItem(card,"primaryValue");
        QVERIFY(primary);
        QVERIFY(primary->property("text").toString().startsWith("72"));
        QVERIFY(!card->property("expanded").toBool());
        auto *details = visualItem(card,"informationDetails");
        QVERIFY(details);
        QVERIFY(QMetaObject::invokeMethod(details,"clicked"));
        QTRY_VERIFY(findCard() && findCard()->property("expanded").toBool());
        QTRY_VERIFY(findCard() && findCard()->property("expanded").toBool());
        auto *detailRows = visualItem(findCard(),"informationDetailRows");
        QVERIFY(detailRows && detailRows->property("active").toBool());
        snapshot(window,"settings-battery");
      }
      if(topic.id=="flashlight") {
        QQuickItem *toggle=nullptr;
        QTRY_VERIFY((toggle=visualItem(page,"flashlightSwitch")));
        QVERIFY(!toggle->isEnabled());
        auto *level=visualItem(page,"flashlightLevel");
        QVERIFY(level);
        QCOMPARE(level->property("stepSize").toInt(),50);
        auto *reading=visualItem(page,"flashlightReading");
        QVERIFY(reading);
        QVERIFY(reading->property("text").toString().startsWith(QStringLiteral("1 / 2")));
        for (const auto *name : {"flashlightLower","flashlightHigher"}) {
          auto *button=visualItem(page,name);
          QVERIFY(button);
          QVERIFY(!button->isEnabled());
        }
        settings->setFlashlight(true);
        QVERIFY(!settings->flashlight().value("pending").toBool());
        snapshot(window,"settings-flashlight");
      }
      if(topic.id=="charging") {
        QQuickItem *slider=nullptr;
        QTRY_VERIFY((slider=visualItem(page,"chargeSlider_start")) && slider->isEnabled());
        auto *stop=visualItem(page,"chargePercent_stop");
        QVERIFY(stop);
        QVERIFY(stop->property("text").toString().contains("80"));
        QVERIFY(visualItem(page,"informationCard_battery.cells"));
        QTRY_VERIFY(visualItem(page,"informationCard_charging-pd-contract"));
        slider->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(window,Qt::Key_Right);
        auto *start=visualItem(page,"chargePercent_start");
        QVERIFY(start);
        QTRY_VERIFY(start->property("text").toString().contains("71"));
        QCOMPARE(stop->property("text").toString(),QStringLiteral("80%"));
        auto *stopSlider=visualItem(page,"chargeSlider_stop");
        QVERIFY(stopSlider && stopSlider->isEnabled());
        QCOMPARE(stopSlider->property("from").toInt(),72);
        stopSlider->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(window,Qt::Key_Right);
        QTRY_VERIFY(stop->property("text").toString().contains("81"));
        QCOMPARE(start->property("text").toString(),QStringLiteral("71%"));
        QVERIFY(bridge.review().isEmpty());
        auto *review=visualItem(page,"reviewChargingThresholds");
        QVERIFY(review && review->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(review,"clicked"));
        QCOMPARE(bridge.guide().value("id").toString(),QStringLiteral("charge.thresholds"));
        QCOMPARE(bridge.draftValues().value("start").toString(),QStringLiteral("71"));
        QCOMPARE(bridge.draftValues().value("end").toString(),QStringLiteral("81"));
        QVERIFY(bridge.review().value("blocked").toBool());
        QVERIFY(bridge.review().value("inApp").toBool());
        auto *sheet = window->findChild<QObject *>("requestReview");
        QVERIFY(sheet);
        QTRY_VERIFY(sheet->findChild<QObject *>("applyReviewedChargingThresholds"));
        QVERIFY(!sheet->findChild<QObject *>("launchTerminal"));
        QVERIFY(!bridge.confirmReview(true,bridge.review().value("token").toString()));
        bridge.cancelReview();
        snapshot(window,"settings-charging");
      }
      if(topic.id=="updates") {
        QVERIFY(visualItem(page,"updateSystem"));
        QQuickItem *stable=nullptr;
        QTRY_VERIFY((stable=visualItem(page,"selection_stable")));
        QVERIFY(stable->property("checked").toBool());
      }
      if (topic.id == "display") {
        auto *miracast = visualItem(page, "findMiracast");
        QVERIFY(miracast && !miracast->isEnabled());
        QVERIFY(!settings->findMiracast());
        QCOMPARE(settings->topics(2, "Miracast").size(), 1);
        QVERIFY(MiracastDiscovery::isAvailableSink(QByteArray::fromHex("00000601111c440036")));
        QVERIFY(!MiracastDiscovery::isAvailableSink(QByteArray::fromHex("00000600901c4400c8")));
        QVERIFY(!MiracastDiscovery::isAvailableSink(QByteArray::fromHex("00000601011c440036")));
        QVERIFY(!MiracastDiscovery::isAvailableSink(QByteArray::fromHex("00000601111c44")));
      }
      if(topic.id=="about") {
        QVERIFY(visualItem(page,"informationCard_mainboard"));
        auto *processor=visualItem(page,"informationCard_soc");
        auto *memory=visualItem(page,"informationCard_memory");
        QVERIFY(processor && memory);
        QCOMPARE(processor->property("text").toString(),QString("Snapdragon 7+ Gen 3"));
        QCOMPARE(memory->property("text").toString(),QString("LPDDR5X"));
        QVERIFY(visualItem(page,"informationCard_media-Camera A"));
        QVERIFY(visualItem(page,"informationCard_media-Camera B"));
        QVERIFY(!visualItem(page,"emptyDeviceInformation"));
        for (int width : {1280,990,480}) {
          window->resize(width,800);
          QQuickItem *heldCard=nullptr;
          qreal heldWidth=0;
          QElapsedTimer unchanged;
          unchanged.start();
          const auto layoutSettled=[&] {
            auto *card=visualItem(page,"informationCard_mainboard");
            if (!card || card->width()<=0 || card!=heldCard || card->width()!=heldWidth) {
              heldCard=card;
              heldWidth=card?card->width():0;
              unchanged.restart();
            }
            return unchanged.elapsed()>=450;
          };
          QTRY_VERIFY_WITH_TIMEOUT(layoutSettled(),4000);
          auto *last=visualItem(page,"informationCard_media-Additional camera device 16");
          QVERIFY(last && last->height()>0);
        }
      }
      if(topic.id=="changelog") {
        const auto entries = settings->changelog().value("entries").toList();
        QVERIFY(!entries.isEmpty());
        const auto newest = entries.first().toMap();
        const auto version = QStringLiteral("Uke Control Qt ") + QStringLiteral(UKE_CONTROL_QT_VERSION);
        QFile feed(QStringLiteral(":/uke-control-qt/changelog/index.json"));
        QVERIFY(feed.open(QIODevice::ReadOnly));
        const auto shippedEntries = QJsonDocument::fromJson(feed.readAll()).object().value("entries").toArray();
        QVERIFY(!shippedEntries.isEmpty());
        const auto shipped = shippedEntries.first().toObject();
        QCOMPARE(shipped.value("version").toString(), version);
        const auto newestKey = version + QLatin1Char('-') + shipped.value("date").toString();
        QCOMPARE(newest.value("key").toString(), newestKey);
        QTRY_VERIFY(visualItem(page, QStringLiteral("informationCard_") + newestKey));
      }
      if(topic.id=="kernel")snapshot(window,"settings-kernel");
      if(topic.id=="nfc") {QVERIFY(visualItem(window->contentItem(),"nfcInspect"));snapshot(window,"settings-nfc");}
      if(topic.id=="usb") {
        QVERIFY(visualItem(window->contentItem(),"usbAutomatic"));
        for (const auto *name : {"usbDeveloperStart", "usbDeveloperStop"}) {
          auto *button = visualItem(window->contentItem(), name);
          QVERIFY(button && !button->isEnabled());
        }
        snapshot(window,"settings-dock");
      }
      if(topic.id=="cpu"||topic.id=="gpu"||topic.id=="sensors") {
        QVERIFY(visualItem(window->contentItem(),"kernelMonitoring"));
        snapshot(window,"settings-"+topic.id);
        if(topic.id=="gpu") {
          // Keep earlier pages in PageRow, rather than clearing navigation.
          QVERIFY(QMetaObject::invokeMethod(window,"openTopic",Q_ARG(QVariant,QString("cpu"))));
          QVERIFY(QMetaObject::invokeMethod(window,"openTopic",Q_ARG(QVariant,QString("gpu"))));
          QTest::qWait(100);
          QVERIFY(window->findChildren<QObject *>("frequencyReview").size()>=2);
          auto *manager=qobject_cast<KernelManager *>(settings->manager());QVERIFY(manager);
          QVERIFY(manager->prepare("gpu:gpu0","maximum","200000000"));
          auto visibleReviews=[&]{int count=0;for(auto *object:window->findChildren<QObject *>("frequencyReview"))if(object->property("visible").toBool())++count;return count;};
          QTRY_COMPARE(visibleReviews(),1);
          QVERIFY(!manager->apply(manager->review().value("token").toString()));
          manager->dismissReview();QTRY_COMPARE(visibleReviews(),0);
        }
      }
      if(topic.id=="storage") {
        auto *sample = visualItem(page, "ufsEventSample");
        QVERIFY(sample && sample->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(sample, "clicked"));
        QVERIFY(!settings->ufsEvents().value("message").toString().isEmpty());
      }
      if(topic.id=="support") {
        auto *earlier = visualItem(page, "earlierReportFolder");
        auto *later = visualItem(page, "laterReportFolder");
        auto *show = visualItem(page, "inspectSavedReport");
        auto *compare = visualItem(page, "compareSavedReports");
        QVERIFY(earlier && later && show && compare);
        QVERIFY(earlier->setProperty("text", QStringLiteral("/tmp/example-before")));
        QTRY_VERIFY(show->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(show, "clicked"));
        QTRY_VERIFY(visualItem(page, "informationCard_report-summary"));
        QVERIFY(later->setProperty("text", QStringLiteral("/tmp/example-after")));
        QTRY_VERIFY(compare->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(compare, "clicked"));
        QTRY_VERIFY(visualItem(page, "informationCard_comparison-summary"));
      }
      if(topic.id=="diagnostics") {
        QQuickItem *sample = nullptr;
        QTRY_VERIFY((sample = visualItem(page, "runtimePowerSample0")) && sample->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(sample, "clicked"));
        QCOMPARE(settings->runtimePower().value("device").toString(), QStringLiteral("example.gpu,0"));
        QVERIFY(!settings->runtimePower().value("message").toString().isEmpty());
        QTRY_VERIFY((sample = visualItem(page, "runtimePowerSample1")) && sample->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(sample, "clicked"));
        QCOMPARE(settings->runtimePower().value("device").toString(), QStringLiteral("example.ufs,0"));
        QVERIFY(!settings->runtimePower().value("message").toString().isEmpty());
      }
      if(topic.id=="memory"||topic.id=="storage"||topic.id=="thermal"||topic.id=="profiles"||topic.id=="diagnostics"||topic.id=="manager-overview") {
        QVERIFY(visualItem(window->contentItem(),"kernelMonitoring"));
        auto *manager=qobject_cast<KernelManager *>(settings->manager());QVERIFY(manager);
        QVERIFY(!manager->state().value("sections").toList().isEmpty());
        QVERIFY(visualItem(window->contentItem(),"resourceValue_memory.swappiness"));
        snapshot(window,"settings-"+topic.id);
      }
    }
    QVERIFY(QMetaObject::invokeMethod(window,"showArea",Q_ARG(QVariant,0)));snapshot(window,"settings-home");
    QVERIFY(QMetaObject::invokeMethod(window,"openSearch"));
    QQuickItem *search=nullptr;QTRY_VERIFY((search=visualItem(window->contentItem(),"topicSearch")));
    search->setProperty("text","kernel");snapshot(window,"settings-search");
    QTRY_VERIFY(!engine.incubationController() || !engine.incubationController()->incubatingObjectCount());
    window->close();
    QVERIFY2(warnings.isEmpty(),qPrintable(warnings.join('\n')));
  }
  void responsiveTilesAndSteppedInput() {
    Bridge bridge(fixture, false);
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend", &bridge);
    engine.rootContext()->setContextProperty("themeIcons", &themeIcons);
    engine.rootContext()->setContextProperty("styleNotice", QString());
    engine.loadFromModule("org.uke.ControlQtTest", "Main");
    QVERIFY(!engine.rootObjects().isEmpty());
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(window);
    window->resize(480, 760);
    window->show();
    window->requestActivate();
    QTRY_VERIFY(window->isActive());

    auto *content = window->contentItem();
    QQuickItem *grid = nullptr;
    QQuickItem *power = nullptr;
    QQuickItem *display = nullptr;
    QTRY_VERIFY((grid = visualItem(content, "quickAccess")));
    QTRY_VERIFY((power = visualItem(grid, "topic_charging")));
    QTRY_VERIFY((display = visualItem(grid, "topic_display")));
    QVERIFY(visualItem(grid, "topic_usb"));
    QVERIFY(visualItem(grid, "topic_keyboard"));
    QVERIFY(!visualItem(grid, "topic_flashlight"));
    QTRY_COMPARE(grid->property("columns").toInt(), 1);
    const auto position=[&grid](QQuickItem *item){return item->mapToItem(grid,QPointF());};
    QTRY_VERIFY(position(display).y() >= position(power).y() + power->height());
    QCOMPARE(power->width(), display->width());
    snapshot(window, "tiles-narrow");
    auto *drawer = window->findChild<QObject *>("navigationDrawer");
    QVERIFY(drawer);
    QTRY_VERIFY(drawer->property("modal").toBool());
    QTRY_VERIFY(drawer->property("position").toReal() < 0.01);

    window->resize(1440, 900);
    QTRY_COMPARE(grid->property("columns").toInt(), 2);
    QTRY_VERIFY(position(display).x() >= position(power).x() + power->width());
    QCOMPARE(position(power).y(), position(display).y());
    QCOMPARE(power->height(),display->height());
    QTRY_VERIFY(!drawer->property("modal").toBool());
    QTRY_VERIFY(drawer->property("position").toReal() > 0.99);
    window->resize(360, 760);
    QTRY_VERIFY(drawer->property("position").toReal() < 0.01);
    window->resize(1440, 900);
    QTRY_VERIFY(drawer->property("position").toReal() > 0.99);
    QTRY_COMPARE(grid->property("columns").toInt(), 2);
    snapshot(window, "tiles-wide");
    const auto previousHeight = display->height();
    display->setProperty("description",QString("Line of explanatory text.\n").repeated(12));
    QTRY_VERIFY(display->height() > previousHeight);
    QTRY_COMPARE(display->height(), power->height());
    auto *usb = visualItem(grid,"topic_usb");
    QVERIFY(usb);
    QTRY_VERIFY(position(usb).y() >= position(display).y() + display->height());

    QVERIFY(QMetaObject::invokeMethod(window,"showArea",Q_ARG(QVariant,2)));
    QTRY_VERIFY(visualItem(content, "topic_flashlight"));
    QVERIFY(visualItem(content, "topic_led"));
    QVERIFY(visualItem(content, "topic_usb/external"));
    QVERIFY(visualItem(content, "topic_sensors/gestures"));
    window->resize(480, 760);
    QTRY_VERIFY((display = visualItem(content, "topic_display/brightness")));
    display->forceActiveFocus(Qt::TabFocusReason);
    QTRY_VERIFY(display->hasActiveFocus());
    QTest::keyClick(window, Qt::Key_Return);
    QTRY_COMPARE(bridge.settings()->property("topic").toMap().value("id").toString(),QString("display"));

    QVERIFY(QMetaObject::invokeMethod(window, "openGuide",
                                      Q_ARG(QVariant, QString("flashlight.level"))));
    QQuickItem *slider = nullptr;
    QTRY_VERIFY((slider = visualItem(content, "slider_percent")) && slider->isEnabled());
    slider->forceActiveFocus(Qt::TabFocusReason);
    QCOMPARE(slider->property("value").toInt(), 1);
    QTest::keyClick(window, Qt::Key_Left);
    QTRY_COMPARE(bridge.draftValues().value("percent").toString(), QString("0"));
    QTest::keyClick(window, Qt::Key_Right);
    QTRY_COMPARE(bridge.draftValues().value("percent").toString(), QString("50"));
    QTest::keyClick(window, Qt::Key_Right);
    QTRY_COMPARE(bridge.draftValues().value("percent").toString(), QString("100"));
    QVERIFY(bridge.review().isEmpty());
    QVERIFY(QMetaObject::invokeMethod(window, "openSearch"));
    QQuickItem *field = nullptr;
    QTRY_VERIFY((field = visualItem(content, "topicSearch")));
    field->setProperty("text", "KALDIRINCA UYANDIR");
    QTRY_VERIFY(visualItem(content, "result_sensors/gestures"));
    QVERIFY(QMetaObject::invokeMethod(window, "goBack"));
    QTRY_COMPARE(bridge.guide().value("id").toString(), QString("flashlight.level"));
    QCOMPARE(bridge.draftValues().value("percent").toString(), QString("100"));
    QVERIFY(bridge.review().isEmpty());

    QVERIFY(QMetaObject::invokeMethod(window, "openGuide",
                                      Q_ARG(QVariant, QString("charge.limit"))));
    QQuickItem *exact = nullptr;
    QTRY_VERIFY((exact = visualItem(content, "exact_percent")) && exact->isEnabled());
    QTRY_VERIFY((slider = visualItem(content, "slider_percent")) && slider->isEnabled());
    bridge.setDraft("percent", "63");
    QTRY_COMPARE(slider->property("value").toInt(), 63);
    QTRY_COMPARE(exact->property("value").toInt(), 63);
    slider->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(window, Qt::Key_Right);
    QTRY_COMPARE(exact->property("value").toInt(), 64);
    QTRY_COMPARE(bridge.draftValues().value("percent").toString(), QString("64"));
    QVERIFY(bridge.review().isEmpty());
    window->close();
  }
  void optionalResourceReads() {
    if(!qEnvironmentVariableIsSet("UKE_QT_TEST_RESOURCE_READS"))QSKIP("Actual resource reads require explicit opt-in");
    QStringList warnings;
    Bridge bridge({},true);QQmlApplicationEngine engine;KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend",&bridge);engine.rootContext()->setContextProperty("themeIcons",&themeIcons);engine.rootContext()->setContextProperty("styleNotice",QString());
    connect(&engine,&QQmlEngine::warnings,this,[&](const QList<QQmlError> &errors){for(const auto &e:errors)warnings<<e.toString();});
    engine.loadFromModule("org.uke.ControlQtTest","Main");QVERIFY(!engine.rootObjects().isEmpty());
    auto *window=qobject_cast<QQuickWindow *>(engine.rootObjects().first());QVERIFY(window);window->resize(720,960);window->show();
    auto *settings=qobject_cast<Settings *>(bridge.settings());auto *manager=qobject_cast<KernelManager *>(settings->manager());QVERIFY(manager);
    for(const auto *id:{"manager-overview","cpu","gpu","memory","storage","thermal","profiles","diagnostics"}) {
      QVERIFY(QMetaObject::invokeMethod(window,"showArea",Q_ARG(QVariant,QString(id)=="storage"?5:9)));
      QVERIFY(QMetaObject::invokeMethod(window,"openTopic",Q_ARG(QVariant,QString(id))));
      QTRY_VERIFY_WITH_TIMEOUT(!settings->busy()&&!manager->busy(),30000);
      QTRY_VERIFY_WITH_TIMEOUT(!manager->state().value("sections").toList().isEmpty(),30000);
      QTest::qWait(1100);manager->refresh();QTRY_VERIFY_WITH_TIMEOUT(!manager->busy(),30000);manager->pause();
      if(QString(id)=="memory")QVERIFY(manager->plot("memory/used").value("points").toInt()>=2);
      snapshot(window,"resource-device-"+QString(id));qInfo("Read-only resource scene completed: %s",id);
    }
    window->close();
    QVERIFY2(warnings.isEmpty(),qPrintable(warnings.join('\n')));
  }
  void optionalDeviceReads() {
    if (!qEnvironmentVariableIsSet("UKE_QT_TEST_DEVICE_READS"))
      QSKIP("Live read-only device checks require explicit opt-in");
    Bridge bridge({}, true);
    for (const auto *id : {"battery.status", "charge.status", "channel.status",
                           "microphone.status", "update.status"}) {
      QVERIFY(bridge.openAction(id));
      bridge.submit();
      QVERIFY2(bridge.message().isEmpty(), qPrintable(bridge.message()));
      QTRY_VERIFY_WITH_TIMEOUT(!bridge.observation().value("running").toBool(), 30000);
      QVERIFY(!bridge.observation().isEmpty());
      const auto status = bridge.observation().value("exitStatus").toInt();
      // These installed providers must report successfully. Individual device
      // values and physical acceptance may still be unavailable or unknown.
      QCOMPARE(status, 0);
      if (QString(id) == "update.status") {
        const auto report = bridge.observation().value("bootReport").toMap();
        QVERIFY(!report.isEmpty());
        const auto original=QJsonDocument::fromJson(bridge.observation().value("raw").toString().toUtf8()).object().toVariantMap();
        QCOMPARE(report,original);
        if(!report.value("complete").toBool())QVERIFY(!report.value("issues").toList().isEmpty());
        QCOMPARE(report.value("slots").toList().size(), 2);
        QVERIFY(report.value("current_slot").isNull() || report.value("current_slot").toString() == "a" || report.value("current_slot").toString() == "b");
      }
      qInfo("Device read completed: %s", id);
    }
    auto *settings=qobject_cast<Settings *>(bridge.settings());
    QVERIFY(settings->open("battery"));QTRY_VERIFY_WITH_TIMEOUT(!settings->busy(),30000);
    settings->loadHistory();QTRY_VERIFY_WITH_TIMEOUT(!settings->history().value("busy").toBool(),30000);
    QVERIFY2(settings->history().value("available").toBool(),qPrintable(settings->history().value("message").toString()));
    QVERIFY(settings->history().value("points").toInt()>=2);
    qInfo("Existing UPower history completed with valid points and explicit gaps");
    settings->close();
    // Render actual installed read-only pages, separately from simulated scenes.
    QStringList warnings;
    QQmlApplicationEngine engine;KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend",&bridge);
    engine.rootContext()->setContextProperty("themeIcons",&themeIcons);
    engine.rootContext()->setContextProperty("styleNotice",QString());
    connect(&engine,&QQmlEngine::warnings,this,[&](const QList<QQmlError> &errors){for(const auto &e:errors)warnings<<e.toString();});
    engine.loadFromModule("org.uke.ControlQtTest","Main");
    QVERIFY(!engine.rootObjects().isEmpty());
    auto *window=qobject_cast<QQuickWindow *>(engine.rootObjects().first());QVERIFY(window);
    window->resize(720,960);window->show();window->requestActivate();QTest::qWait(250);
    for(const auto *topic:{"usb","charging","nfc","cpu","gpu","sensors"}) {
      const QString id(topic);const int area=id=="charging"?1:id=="cpu"||id=="gpu"||id=="sensors"?9:3;
      QVERIFY(QMetaObject::invokeMethod(window,"showArea",Q_ARG(QVariant,area)));
      QVERIFY(QMetaObject::invokeMethod(window,"openTopic",Q_ARG(QVariant,QString(topic))));
      QTRY_VERIFY_WITH_TIMEOUT(!settings->busy(),30000);
      QVERIFY2(settings->notice().isEmpty(),qPrintable(settings->notice()));
      if(id!="cpu"&&id!="gpu"&&id!="sensors")QVERIFY(!settings->information().isEmpty());
      if(id=="cpu"||id=="gpu"||id=="sensors") {
        auto *manager=qobject_cast<KernelManager *>(settings->manager());QVERIFY(manager);
        QTRY_VERIFY_WITH_TIMEOUT(!manager->busy(),30000);
        if(id=="sensors")QTRY_VERIFY_WITH_TIMEOUT(!manager->sensors().isEmpty(),30000);else QTRY_VERIFY_WITH_TIMEOUT(!manager->devices().isEmpty(),30000);
        if(id=="sensors"){manager->setInterval(1);manager->start();}
        QTest::qWait(2200);manager->refresh();QTRY_VERIFY_WITH_TIMEOUT(!manager->busy(),30000);
        manager->pause();
      }
      if(QString(topic)=="nfc")qobject_cast<NfcReader *>(settings->nfc())->inspect();
      snapshot(window,"device-"+QString(topic));
      qInfo("Installed kernel information page completed: %s",topic);
    }
    window->close();
    QVERIFY2(warnings.isEmpty(),qPrintable(warnings.join('\n')));
  }
  void typedReadsAndCancellation() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.openAction("status"));
    bridge.submit();
    QTRY_VERIFY(!bridge.observation().value("running").toBool());
    QMap<QString, QString> values;
    for (const auto &entry : bridge.observation().value("rows").toList()) {
      const auto row = entry.toMap();
      values[row.value("key").toString()] = row.value("value").toString();
    }
    QCOMPARE(values["unknown"], "Unknown (not reported)");
    QCOMPARE(values["cycles"], "0");
    QCOMPARE(values["current_ma"], "-42");
    QVERIFY(bridge.openAction("charge.status"));
    bridge.submit();
    QVERIFY(bridge.observation().value("running").toBool());
    bridge.cancelRead();
    QVERIFY(bridge.observation().value("cancelled").toBool());
    bridge.refresh();
    QVERIFY(bridge.observation().value("running").toBool());
    QTRY_VERIFY_WITH_TIMEOUT(!bridge.observation().value("running").toBool(),
                             4000);
    QCOMPARE(bridge.observation().value("exitStatus").toInt(), 69);
    QVERIFY(bridge.observation().value("error").toString().contains(
        "Synthetic provider error"));
    QVERIFY(!bridge.observation().value("raw").toString().contains(
        "Synthetic provider error"));
    for (int i = 0; i < 4; ++i) {
      bridge.refresh();
      bridge.leaveGuide();
      QVERIFY(bridge.observation().isEmpty());
    }
  }
  void frozenReviewAndAdmission() {
    Bridge bridge(fixture, false);
    QVERIFY(!bridge.confirmReview(true, ""));
    QVERIFY(bridge.openAction("charge.mode"));
    bridge.submit();
    QVERIFY(bridge.review().value("blocked").toBool());
    QVERIFY(
        !bridge.confirmReview(true, bridge.review().value("token").toString()));
    bridge.setDraft("mode", "firmware");
    QVERIFY(bridge.review().isEmpty());
    bridge.submit();
    QVERIFY(bridge.review().value("command").toString().contains("firmware"));
    bridge.setDraft("mode", "not-a-mode");
    bridge.submit();
    QVERIFY(!bridge.message().isEmpty());
    QVERIFY(bridge.review().isEmpty());
    QVERIFY(!bridge.confirmReview(true, ""));
    Bridge readOnly({}, true);
    QVERIFY(readOnly.openAction("charge.mode"));
    readOnly.submit();
    QVERIFY(readOnly.review().value("blocked").toBool());
    QVERIFY(!readOnly.confirmReview(true, ""));
    QVERIFY(bridge.openAction("update.apply"));
    bridge.submit();
    QCOMPARE(bridge.review().value("token").toString(), "APPLY");
    QVERIFY(!bridge.confirmReview(true, "apply"));
    QVERIFY(!bridge.confirmReview(false, "APPLY"));
    QVERIFY(!bridge.confirmReview(
        true, "APPLY")); // fixture remains blocked even with exact consent
    auto unavailable = fixture;
    unavailable.results.insert("status", QJsonObject{{"data", QJsonObject{{"available", false}}}});
    Bridge unavailableBridge(unavailable, false);
    QVERIFY(unavailableBridge.openAction("status"));
    unavailableBridge.submit();
    QTRY_VERIFY(!unavailableBridge.observation().value("running").toBool());
    QCOMPARE(unavailableBridge.observation().value("state").toString(), QString("Provider unavailable"));
    QCOMPARE(unavailableBridge.observation().value("icon").toString(), QString("dialog-warning"));
  }
  void startupGuideRemainsVisible() {
    Bridge bridge(fixture, false);
    QVERIFY(bridge.openAction("charge.mode"));
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend", &bridge);
    engine.rootContext()->setContextProperty("themeIcons", &themeIcons);
    engine.rootContext()->setContextProperty("styleNotice", QString());
    engine.loadFromModule("org.uke.ControlQtTest", "Main");
    QVERIFY(!engine.rootObjects().isEmpty());
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(window);
    QTest::qWait(300);
    QCOMPARE(bridge.guide().value("id").toString(), QString("charge.mode"));
    auto *guide = visualItem(window->contentItem(), "guidePage");
    QVERIFY(guide);
    QVERIFY(guide->isVisible());
    window->close();
  }
  void qmlNavigationAndEveryGuide() {
    Bridge bridge(fixture, false);
    QStringList warnings;
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.rootContext()->setContextProperty("backend", &bridge);
    engine.rootContext()->setContextProperty("themeIcons", &themeIcons);
    engine.rootContext()->setContextProperty("styleNotice", QString());
    connect(&engine, &QQmlEngine::warnings, this,
            [&](const QList<QQmlError> &errors) {
              for (const auto &error : errors)
                warnings << error.toString();
            });
    engine.loadFromModule("org.uke.ControlQtTest", "Main");
    QVERIFY2(!engine.rootObjects().isEmpty(), qPrintable(warnings.join('\n')));
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(window);
    window->resize(480, 720);
    window->show();
    QTest::qWait(100);
    auto *drawer = window->findChild<QObject *>("navigationDrawer");
    QVERIFY(drawer);
    auto *menuIcon = drawer->property("handleClosedIcon").value<QObject *>();
    auto *closeIcon = drawer->property("handleOpenIcon").value<QObject *>();
    QVERIFY(menuIcon);
    QVERIFY(closeIcon);
    QCOMPARE(menuIcon->property("name").toString(), themeIcons.names().value("application-menu").toString());
    QCOMPARE(closeIcon->property("name").toString(), themeIcons.names().value("window-close").toString());
    QVERIFY(QMetaObject::invokeMethod(drawer, "open"));
    QTRY_VERIFY(drawer->property("position").toReal() > 0.99);
    snapshot(window, "navigation-drawer");
    QVERIFY(QMetaObject::invokeMethod(drawer, "close"));
    QTRY_VERIFY(drawer->property("position").toReal() < 0.01);
    QCOMPARE(bridge.search("").size(), int(actions().size()));
    QCOMPARE(bridge.search("no-such-action-98765").size(), 0);
    for (int area = 0; area < bridge.areas().size(); ++area) {
      QVERIFY(QMetaObject::invokeMethod(window, "showArea", Q_ARG(QVariant, area)));
      QCoreApplication::processEvents();
      QCOMPARE(bridge.section(), area);
      snapshot(window, "area-" + QString::number(area));
    }
    QVERIFY(QMetaObject::invokeMethod(window, "showArea", Q_ARG(QVariant, 0)));
    QCoreApplication::processEvents();
    QQuickItem *categoryCard = nullptr;
    QTRY_VERIFY((categoryCard = visualItem(window->contentItem(), "topic_charging")));
    QVERIFY(QMetaObject::invokeMethod(categoryCard, "clicked"));
    QCOMPARE(bridge.settings()->property("topic").toMap().value("id").toString(),QString("charging"));
    QQuickItem *chargingPage = nullptr;
    QTRY_VERIFY((chargingPage = visualItem(window->contentItem(), "topicPage")) &&
                chargingPage->window() == window && chargingPage->isEnabled());
    QTRY_VERIFY(!bridge.settings()->property("busy").toBool());
    QVERIFY(QMetaObject::invokeMethod(window, "openCatalog", Q_ARG(QVariant, -1)));
    QCoreApplication::processEvents();
    QQuickItem *catalog = nullptr;
    QTRY_VERIFY((catalog = visualItem(window->contentItem(), "catalogPage")));
    QTRY_COMPARE(catalog->property("resultCount").toInt(), int(actions().size()));
    auto *search = visualItem(window->contentItem(), "advancedSearch");
    QVERIFY(search);
    search->setProperty("text", "no-such-action-98765");
    QTRY_COMPARE(catalog->property("resultCount").toInt(), 0);
    auto *reset = visualItem(window->contentItem(), "resetCatalog");
    QVERIFY(reset);
    QVERIFY(QMetaObject::invokeMethod(reset, "clicked"));
    QTRY_COMPARE(catalog->property("resultCount").toInt(), int(actions().size()));
    search->setProperty("text", "charge.mode");
    snapshot(window, "catalog-filtered");
    for (const auto &entry : actions()) {
      QVERIFY(QMetaObject::invokeMethod(
          window, "openGuide",
          Q_ARG(QVariant, QString::fromStdString(entry.id))));
      QCoreApplication::processEvents();
      QTest::qWait(20);
      QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
      QCOMPARE(bridge.guide().value("id").toString(),
               QString::fromStdString(entry.id));
      QCOMPARE(window->width(), 480);
      const auto guides = window->findChildren<QQuickItem *>("guidePage");
      QVERIFY2(!guides.isEmpty(), entry.id.c_str());
      QVERIFY2(guides.size() <= 2,
               qPrintable(QString("%1 guide pages retained for %2")
                              .arg(guides.size())
                              .arg(QString::fromStdString(entry.id))));
      bool inScene = false;
      for (const auto *guide : guides)
        if (guide->window() == window && guide->isVisible())
          inScene = true;
      QVERIFY2(inScene, entry.id.c_str());
      QVERIFY(bridge.observation().isEmpty());
      QVERIFY(bridge.review().isEmpty());
      QQuickItem *submit = nullptr;
      // Kirigami disables pages during transitions. Reacquire the visible
      // control while waiting: the outgoing page may be destroyed meanwhile.
      if (entry.id == "charge.night-schedule") {
        const auto scheduleSubmitEnabled = [&](bool enabled) {
          auto *page = visualItem(window->contentItem(), "guidePage");
          auto *control = page ? visualItem(page, "submitRequest") : nullptr;
          return page && page->isEnabled() && control && control->isEnabled() == enabled;
        };
        QVERIFY(bridge.draftValues().value("mode").toString().isEmpty());
        QTRY_VERIFY_WITH_TIMEOUT(scheduleSubmitEnabled(false), 1500);
        bridge.setDraft("mode", "on");
        QTRY_VERIFY(scheduleSubmitEnabled(true));
        bridge.setDraft("wake", "24:00");
        QTRY_VERIFY(scheduleSubmitEnabled(false));
        bridge.setDraft("wake", "07:30");
      }
      QTRY_VERIFY2_WITH_TIMEOUT(
          (submit = visualItem(window->contentItem(), "submitRequest")) &&
              submit->isEnabled(), entry.id.c_str(), 1500);
      auto *submitAccess = QAccessible::queryAccessibleInterface(submit);
      QVERIFY(submitAccess);
      QVERIFY(!submitAccess->text(QAccessible::Name).isEmpty());
      if (entry.id == "channel.set" || entry.id == "update.apply")
        snapshot(window, QString::fromStdString(entry.id));
    }
    QVERIFY(QMetaObject::invokeMethod(window, "openCatalog", Q_ARG(QVariant, -1)));
    QCoreApplication::processEvents();
    QVERIFY(bridge.guide().isEmpty());
    QTRY_VERIFY((search = visualItem(window->contentItem(), "advancedSearch")));
    QCOMPARE(search->property("text").toString(), QString("charge.mode"));
    search->setProperty("text", "no-such-action-98765");
    QCoreApplication::processEvents();
    QCOMPARE(search->property("text").toString(), QString("no-such-action-98765"));
    search->setProperty("text", "");
    QVERIFY(QMetaObject::invokeMethod(window, "openGuide", Q_ARG(QVariant, QString("status"))));
    QCoreApplication::processEvents();
    QQuickItem *submit = nullptr;
    QTRY_VERIFY((submit = visualItem(window->contentItem(), "submitRequest")) && submit->isEnabled());
    QVERIFY(QMetaObject::invokeMethod(submit, "clicked"));
    QVERIFY(bridge.observation().value("running").toBool());
    QVERIFY(!submit->isEnabled());
    QTRY_VERIFY(!bridge.observation().value("running").toBool());
    snapshot(window, "read-complete");
    auto *refresh = visualItem(window->contentItem(), "refreshRead");
    QVERIFY(refresh);
    QVERIFY(QMetaObject::invokeMethod(refresh, "clicked"));
    QVERIFY(bridge.observation().value("running").toBool());
    auto *stop = visualItem(window->contentItem(), "stopRead");
    QVERIFY(stop);
    QVERIFY(QMetaObject::invokeMethod(stop, "clicked"));
    QVERIFY(bridge.observation().value("cancelled").toBool());
    QVERIFY(QMetaObject::invokeMethod(window, "openGuide",
                                      Q_ARG(QVariant, QString("charge.mode"))));
    bridge.submit();
    QCoreApplication::processEvents();
    auto *review = window->findChild<QObject *>("requestReview");
    QVERIFY(review);
    QVERIFY(review->property("visible").toBool());
    QQuickItem *mode = nullptr;
    QTRY_VERIFY_WITH_TIMEOUT(
        (mode = visualItem(window->contentItem(), "parameter_mode")), 2000);
    auto *accessible = QAccessible::queryAccessibleInterface(mode);
    QVERIFY(accessible);
    QVERIFY(!accessible->text(QAccessible::Name).isEmpty());
    auto *launch = review->findChild<QObject *>("launchTerminal");
    QVERIFY(launch);
    QVERIFY(!launch->property("enabled").toBool());
    snapshot(window, "review-charge");
    QVERIFY(QMetaObject::invokeMethod(review, "reject"));
    QCoreApplication::processEvents();
    QVERIFY(bridge.review().isEmpty());
    QVERIFY(QMetaObject::invokeMethod(window, "openGuide", Q_ARG(QVariant, QString("update.status"))));
    bridge.submit();
    QTRY_VERIFY(!bridge.observation().value("running").toBool());
    QQuickItem *bootCurrent = nullptr;
    QTRY_VERIFY((bootCurrent = visualItem(window->contentItem(), "informationCard_runningBoot")));
    auto *slot = visualItem(bootCurrent,"primaryValue");
    QVERIFY(slot);
    QCOMPARE(slot->property("text").toString(), QString("Slot B"));
    auto *nextBoot = visualItem(window->contentItem(), "informationCard_nextBoot");
    QVERIFY(nextBoot);
    auto *pending = visualItem(nextBoot,"primaryLabel");
    QVERIFY(pending);
    QCOMPARE(pending->property("text").toString(), QString("No slot change is pending"));
    snapshot(window, "kernel-slot-status");
    QVERIFY(QMetaObject::invokeMethod(window, "openGuide", Q_ARG(QVariant, QString("boot.set-slot"))));
    QCoreApplication::processEvents();
    snapshot(window, "slot-selection");
    QVERIFY(QMetaObject::invokeMethod(window, "showArea", Q_ARG(QVariant, 0)));
    window->resize(1100, 760);
    QTest::qWait(100);
    snapshot(window, "overview-wide");
    window->close();
    bridge.cancelRead();
    QVERIFY2(warnings.isEmpty(), qPrintable(warnings.join('\n')));
  }
};
int main(int argc, char **argv) {
  KIconTheme::initTheme();
  QApplication app(argc, argv);
  KLocalizedString::setApplicationDomain("uke-control-qt");
  KStyleManager::initStyle();
  QQuickStyle::setStyle("org.kde.desktop");
  qmlRegisterType<uq::FaceEnrollmentPreview>("org.uke.settings",1,0,"FaceEnrollmentPreview");
  qmlRegisterType<HistoryPlot>("org.uke.settings",1,0,"HistoryPlot");
  qmlRegisterType<TimePlot>("org.uke.settings",1,0,"TimePlot");
  KirigamiTests tests;
  return QTest::qExec(&tests, argc, argv);
}
#include "kirigami.moc"
