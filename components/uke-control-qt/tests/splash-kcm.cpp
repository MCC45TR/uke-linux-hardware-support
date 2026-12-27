// SPDX-License-Identifier: MIT
#include <KPluginFactory>
#include <KQuickConfigModule>
#include <QApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    if (argc != 2) return 1;
    KPluginMetaData metadata(QString::fromLocal8Bit(argv[1]));
    auto module = KQuickConfigModuleLoader::loadModule(metadata, &app);
    if (!module) {
        qCritical() << module.errorString;
        return 2;
    }
    auto *ui = module.plugin->mainUi();
    if (!ui) {
        qCritical() << module.plugin->errorString();
        return 3;
    }
    QQuickWindow window;
    window.resize(390, 720);
    ui->setParentItem(window.contentItem());
    ui->setSize(window.size());
    window.show();
    QTimer::singleShot(300, &app, [&] {
        auto *label = ui->findChild<QObject *>("sampleTitle");
        if (label) qInfo() << "Startup preview:" << label->property("text").toString();
        app.exit(label && label->property("text").toString().contains("64") ? 0 : 4);
    });
    return app.exec();
}
