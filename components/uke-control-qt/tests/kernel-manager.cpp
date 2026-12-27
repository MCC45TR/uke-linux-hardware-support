// SPDX-License-Identifier: MIT
#include "../src/kernel-manager.hpp"
#include "../src/sensor-snapshot.hpp"
#include "../src/frequency-source.hpp"
#include "manager-fixture.hpp"
#include "uke-control-qt-model/time-plot-qt.h"
#include "uke-control-qt-model/src/time_plot.cxxqt.h"
#include <KLocalizedString>
#include <QImage>
#include <QPainter>
#include <QQuickWindow>
#include <QtTest>
#include <atomic>
using namespace uq;
class ManagerTests:public QObject {
    Q_OBJECT
private slots:
    void initTestCase() {
        KLocalizedString::setApplicationDomain("uke-control-qt");
    }

    void chartsRepaintAfterPaletteChanges() {
        struct Probe final : QQuickPaintedItem {
            std::atomic<int> paints{0};
            void paint(QPainter *) override { ++paints; }
        };
        QQuickWindow window;
        window.resize(240, 120);
        Probe chart, history;
        uq::chart::configure(chart);
        uq::chart::configure_history(history);
        for (auto *item : {&chart, &history}) {
            item->setParentItem(window.contentItem());
            item->setSize({120, 120});
        }
        history.setX(120);
        window.show();
        QTRY_VERIFY(chart.paints.load() && history.paints.load());
        for (auto type : {QEvent::ApplicationPaletteChange, QEvent::PaletteChange}) {
            const int before = chart.paints.load(), previous = history.paints.load();
            for (auto *item : {&chart, &history}) {
                QEvent event(type);
                QCoreApplication::sendEvent(item, &event);
            }
            QTRY_VERIFY(chart.paints.load() > before && history.paints.load() > previous);
        }
    }

    void sensorReports() {
        const QVariantMap enabled{{"enabled", true}, {"ready", true}};
        const QVariantMap entries{{"pedometer", enabled}, {"sar", enabled},
                                  {"tilt", QVariantMap{{"enabled", false}, {"ready", true}}}};
        const auto parse = [&](const QJsonArray &rows) {
            return sensorSnapshot(QJsonDocument(QJsonObject{{"samples", rows}}).toJson(), entries);
        };
        QJsonObject step{{"name", "pedometer"}, {"sequence", 1}, {"ticks", 100}, {"value", 0}};
        QJsonObject sar{{"name", "sar"}, {"sequence", 2}, {"ticks", 101}, {"value", -5}};
        const auto rows = parse({step, sar});
        QVERIFY(rows);
        QCOMPARE(rows->size(), 2);
        QCOMPARE(rows->value("pedometer").toMap().value("raw").toString(), QString("0"));
        QCOMPARE(rows->value("sar").toMap().value("raw").toString(), QString("-5"));
        QVERIFY(parse({}) && parse({})->isEmpty());
        QVERIFY(!sensorSnapshot("{}", entries));
        QVERIFY(!parse({step, step}));
        for (const auto &key : step.keys()) {
            auto incomplete = step;
            incomplete.remove(key);
            QVERIFY(!parse({sar, incomplete}));
        }
        for (const auto &name : {"tilt", "unknown", ""}) {
            auto unexpected = step;
            unexpected["name"] = name;
            QVERIFY(!parse({unexpected}));
        }
        step["ticks"] = 0;
        QVERIFY(!parse({step}));
        sar["value"] = 1.5;
        QVERIFY(!parse({sar}));
        sar["value"] = "0";
        QVERIFY(!parse({sar}));
    }
    void algorithmReports() {
        const QVariantMap enabled{{"enabled", true}, {"ready", true}};
        const QVariantMap entries{{"screen_down", enabled}, {"eqm", enabled}, {"amd", enabled}};
        const auto parse = [&](const QJsonArray &rows) {
            return sensorSnapshot(QJsonDocument(QJsonObject{{"samples", QJsonArray{}},
                {"algorithm_samples", rows}}).toJson(), entries);
        };
        QJsonObject row{{"name", "screen_down"}, {"sequence", 7}, {"ticks", 123},
                        {"values", QJsonArray{1, -0.5}}};
        const auto parsed = parse({row});
        QVERIFY(parsed);
        QCOMPARE(parsed->value("screen_down").toMap().value("raw").toString(), QString("1, -0.5"));
        QVERIFY(!parse({row, row}));
        row["name"] = "eqm";
        QVERIFY(!parse({row}));
        row["name"] = "amd";
        row["values"] = QJsonArray{3};
        QVERIFY(!parse({row}));
        row["values"] = QJsonArray{0};
        QVERIFY(parse({row}));
    }
    void boundsAndGovernors() {
        const auto d=managerDevice();
        QVERIFY(frequencyRefusal(d,"maximum","200000").isEmpty());
        QVERIFY(!frequencyRefusal(d,"maximum","400000").isEmpty());
        QVERIFY(!frequencyRefusal(d,"maximum","0200000").isEmpty());
        QVERIFY(!frequencyRefusal(d,"../../governor","performance").isEmpty());
        QVERIFY(!frequencyRefusal(d,"governor","userspace").isEmpty());
        QVERIFY(frequencyRefusal(d,"governor","performance").isEmpty());
        auto limited=d;limited["maximum"]="100000";
        QCOMPARE(frequencyRefusal(limited,"minimum","200000"),QString("minimum_exceeds_maximum"));
        limited["writable"]=false;QVERIFY(!frequencyRefusal(limited,"minimum","100000").isEmpty());
        QVERIFY(!frequencyRefusal(managerDevice("gpu"),"maximum","0").isEmpty());
        QVERIFY(!frequencyRefusal(d,"minimum","0").isEmpty());
    }
    void cpuCounters() {
        const QJsonObject before{{"ticks", QJsonObject{{"cpu0", QJsonArray{100,0,50,800,50,0,0,0}}}}};
        const QJsonObject after{{"ticks", QJsonObject{{"cpu0", QJsonArray{120,0,60,850,50,0,0,0}}}}};
        const auto next = std::make_shared<std::atomic_int>(0);
        KernelManager manager({}, nullptr, true, [next, before, after] {
            return next->fetch_add(1) == 1 ? after : before;
        });
        const auto load = [&] { return manager.state().value("cores").toList().value(0).toMap().value("load"); };
        manager.open("cpu");
        QTRY_VERIFY(!manager.busy());
        QVERIFY(load().isNull());
        manager.refresh();
        QTRY_VERIFY(!manager.busy());
        QCOMPARE(load().toDouble(), 37.5);
        manager.refresh();
        QTRY_VERIFY(!manager.busy());
        QVERIFY(load().isNull());
        manager.refresh();
        QTRY_VERIFY(!manager.busy());
        QVERIFY(load().isNull());
    }
    void simulationIsolationAndCombinedState() {
        Fixture f;f.enabled=true;f.results["manager.sample"]=QJsonObject{{"data",managerSample()}};f.results["sensors.once"]=QJsonObject{{"data",managerSensors()}};
        KernelManager manager(f);manager.open("cpu");
        QCOMPARE(manager.devices().size(),2);QVERIFY(!manager.active());
        QCOMPARE(manager.state().value("values").toMap().value("cpu:policy0").toMap().value("frequency").toDouble(),200.);
        QCOMPARE(manager.current("cpu:policy0","maximum"),QString("300000"));
        QCOMPARE(manager.choices("cpu:policy0","governor").size(),2);
        manager.start();QVERIFY(manager.active());
        QVERIFY(manager.prepare("cpu:policy0","maximum","200000"));
        QVERIFY(manager.review().value("blocked").toBool());QVERIFY(!manager.apply(manager.review().value("token").toString()));
        manager.open("sensors");QVERIFY(manager.review().isEmpty());QVERIFY(!manager.active());QCOMPARE(manager.sensors().size(),3);
        QVERIFY(!manager.state().value("sensorValues").toMap().value("SensorProxy/CompassHeading").toMap().value("value").isValid());
        manager.selectSensor("SensorProxy/LightLevel");QTest::qWait(3);manager.refresh();QTest::qWait(3);manager.refresh();
        QVERIFY(manager.plot("sensor:SensorProxy/LightLevel").value("points").toInt()>=2);
        manager.pause();QVERIFY(!manager.active());
    }
    void historyBoundAndInspection() {
        Fixture f;f.enabled=true;f.results["manager.sample"]=QJsonObject{{"data",managerSample()}};
        KernelManager manager(f);manager.open("gpu");
        for(int i=0;i<605;++i){QTest::qWait(2);manager.refresh();}
        const auto report=manager.plot("gpu:gpu0/frequency",600,300);
        QVERIFY(report.value("points").toInt()<=600);QVERIFY(report.value("points").toInt()>1);
        QQuickWindow window;window.resize(480,240);TimePlot plot;plot.setParentItem(window.contentItem());plot.setWidth(480);plot.setHeight(200);plot.setReport(report);window.show();
        QTest::qWait(50);QTest::mouseMove(&window,QPoint(200,80));QTest::mouseClick(&window,Qt::LeftButton,Qt::NoModifier,QPoint(200,80));QTRY_VERIFY(!plot.property("cursor").toString().isEmpty());
        manager.pause();
    }
    void rustChartPaintsThemeColorsAndKeepsGaps() {
        const auto first = QJsonArray{QJsonObject{{"time", 1}, {"value", 40}}, QJsonObject{{"time", 3}, {"value", 40}}};
        const auto second = QJsonArray{QJsonObject{{"time", 17}, {"value", 40}}, QJsonObject{{"time", 19}, {"value", 40}}};
        const auto report = QJsonObject{{"start", 0}, {"end", 20}, {"minimum", 0}, {"maximum", 100},
            {"segments", QJsonArray{first, second}}}.toVariantMap();
        TimePlot chart;
        chart.setWidth(320);
        chart.setHeight(180);
        QSignalSpy colors(&chart, SIGNAL(coloursChanged()));
        const QColor accent("#ff0031");
        chart.setForeground(QColor("#111111"));
        chart.setAccent(accent);
        chart.setAccent(accent);
        chart.setAccent(QColor{});
        QCOMPARE(colors.size(), 2);
        chart.setReport(report);
        QImage image(320, 180, QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::transparent);
        QPainter painter(&image);
        chart.paint(&painter);
        painter.end();
        bool onLeft = false, onRight = false;
        for (int y = 0; y < image.height(); ++y) {
            for (int x = 0; x < image.width(); ++x) {
                if (image.pixelColor(x, y) != accent) continue;
                QVERIFY(x < 140 || x > 220);
                onLeft |= x < 140;
                onRight |= x > 220;
            }
        }
        QVERIFY(onLeft && onRight);
    }
    void rustBatteryHistoryPaintsSeparateSamples() {
        HistoryPlot chart;
        chart.setWidth(256);
        chart.setHeight(202);
        const QColor accent("#ff0031");
        chart.setAccent(accent);
        QSignalSpy updates(&chart, SIGNAL(reportChanged()));
        constexpr qint64 start = 1796230000;
        const auto left = QJsonArray{QJsonObject{{"time", start + 900}, {"value", 25}}};
        const auto right = QJsonArray{QJsonObject{{"time", start + 2700}, {"value", 75}}};
        const auto report = QJsonObject{{"start", start}, {"end", start + 3600},
            {"segments", QJsonArray{left, right}}}.toVariantMap();
        chart.setReport(report);
        chart.setReport(report);
        QCOMPARE(updates.size(), 1);
        QImage image(256, 202, QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::transparent);
        QPainter painter(&image);
        chart.paint(&painter);
        painter.end();
        QCOMPARE(image.pixelColor(92, 132), accent);
        QCOMPARE(image.pixelColor(192, 52), accent);
        QVERIFY(image.pixelColor(142, 92) != accent);
    }
    void asyncDeliveryAndPausedInitialRead() {
        // No sysfs or commands: only the production asynchronous delivery path.
        KernelManager manager({},nullptr,true,[]{QThread::msleep(5);return managerSample();});
        manager.open("cpu");QVERIFY(manager.busy());
        QTest::qSleep(20); // Worker is done; its queued result is not delivered yet.
        QVERIFY(manager.busy());QVERIFY(manager.devices().isEmpty());
        QTRY_VERIFY(!manager.busy());QCOMPARE(manager.devices().size(),2);
        const int revision=manager.revision();manager.refresh();manager.pause();
        QTRY_VERIFY(!manager.busy());QVERIFY(manager.revision()>revision);
        QCOMPARE(manager.devices().size(),2);QVERIFY(!manager.active());
    }
    void changingPageDoesNotPublishTheOutstandingSample() {
        auto oldPage = managerSample();
        oldPage["powerProfile"] = "stale-profile";
        auto newPage = managerSample();
        newPage["powerProfile"] = "current-profile";
        const auto reads = std::make_shared<std::atomic_int>(0);
        bool sawStaleProfile = false;
        KernelManager manager({}, nullptr, true, [reads, oldPage, newPage] {
            return reads->fetch_add(1) == 0 ? oldPage : newPage;
        });
        connect(&manager, &KernelManager::changed, &manager, [&] {
            if (manager.state().value("powerProfile").toString() == "stale-profile")
                sawStaleProfile = true;
        });
        manager.open("cpu");
        QVERIFY(manager.busy());
        manager.open("memory");
        QTRY_COMPARE(manager.state().value("powerProfile").toString(), QString("current-profile"));
        QCOMPARE(reads->load(), 2);
        QVERIFY(!sawStaleProfile);
        QVERIFY(!manager.busy());
    }
    void resourceReviewAndPrivateExport() {
        Fixture f;f.enabled=true;f.results["manager.sample"]=QJsonObject{{"data",managerSample()}};
        KernelManager manager(f);manager.open("memory");
        QCOMPARE(manager.state().value("controls").toList().size(),3);
        QVERIFY(!manager.prepareResource("memory.swappiness","201"));
        QVERIFY(manager.prepareResource("memory.swappiness","61"));QVERIFY(manager.review().value("blocked").toBool());
        QVERIFY(!manager.apply(manager.review().value("token").toString()));
        manager.open("profiles");QVERIFY(manager.prepareApplication("app-example.scope","background"));
        QVERIFY(!manager.apply(manager.review().value("token").toString()));
        QTemporaryDir dir;QVERIFY(dir.isValid());const auto path=dir.filePath("session.txt");
        QVERIFY(manager.exportReport(QUrl::fromLocalFile(path)));QFile file(path);QVERIFY(file.open(QIODevice::ReadOnly));
        QVERIFY(file.readAll().contains("Senemos Kernel Manager"));
        QVERIFY(!(QFileInfo(path).permissions()&QFileDevice::ReadOther));
        QVERIFY(!manager.exportReport(QUrl("https://example.invalid/report")));
    }
    void resourceEventsRemainInTheReportAcrossPages() {
        auto before = managerSample();
        before["powerProfile"] = "balanced";
        auto after = before;
        after["powerProfile"] = "profile-test-performance";
        std::atomic_int reads = 0;
        KernelManager manager({}, nullptr, true, [&] { return reads.fetch_add(1) == 0 ? before : after; });
        manager.open("memory");
        QTRY_VERIFY(!manager.busy());
        QVERIFY(!manager.summary().contains("profile-test-performance"));
        manager.refresh();
        QTRY_VERIFY(!manager.busy());
        QCOMPARE(manager.state().value("events").toList().size(), 1);
        QVERIFY(manager.summary().contains("profile-test-performance"));

        manager.open("storage");
        QVERIFY(!manager.state().contains("events"));
        QVERIFY(manager.summary().contains("profile-test-performance"));
        QTRY_VERIFY(!manager.busy());
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const auto path = dir.filePath("session.txt");
        QVERIFY(manager.exportReport(QUrl::fromLocalFile(path)));
        QFile file(path);
        QVERIFY(file.open(QIODevice::ReadOnly));
        const auto exported = file.readAll();
        QVERIFY(exported.contains("profile-test-performance"));
        QVERIFY(exported.contains("\tcpu:policy0/frequency\t200\n"));
    }
    void transientChannelBudget() {
        auto sample=managerSample();auto resources=sample.value("resources").toObject();QJsonObject metrics;
        for(int i=0;i<300;++i)metrics[QString("transient/%1").arg(i,3,10,QChar('0'))]=i;
        resources["metrics"]=metrics;sample["resources"]=resources;
        Fixture f;f.enabled=true;f.results["manager.sample"]=QJsonObject{{"data",sample}};
        KernelManager manager(f);manager.open("memory");
        QCOMPARE(manager.plot("transient/000").value("points").toInt(),0);
        QCOMPARE(manager.plot("transient/299").value("points").toInt(),1);
    }
};
QTEST_MAIN(ManagerTests)
#include "kernel-manager.moc"
