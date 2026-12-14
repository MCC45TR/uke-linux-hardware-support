// SPDX-License-Identifier: MIT
#include <LayerShellQt/window.h>
#include <QApplication>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QDragMoveEvent>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QWindow>
#include <QScreen>
#include <QSocketNotifier>
#include <QUrl>
#include <QWidget>
#include <QUuid>
#include <cstdio>
#include <unistd.h>

namespace {
constexpr auto taskId = "application/x-orgkdeplasmataskmanager_taskbuttonitem";
constexpr auto taskUrl = "text/x-orgkdeplasmataskmanager_taskurl";

class DropTarget final : public QWidget {
    QJsonObject route;

    bool offered(const QMimeData *data) const {
        return data && (route.value("taskDrag").toBool() ?
            (data->hasFormat(taskId) || data->hasFormat(taskUrl)) : data->hasUrls());
    }

    void dragEnterEvent(QDragEnterEvent *event) override {
        if (offered(event->mimeData()) && (event->possibleActions() & Qt::CopyAction)) {
            event->setDropAction(Qt::CopyAction);
            event->accept();
        }
    }

    void dragMoveEvent(QDragMoveEvent *event) override {
        if (offered(event->mimeData()) && (event->possibleActions() & Qt::CopyAction)) {
            event->setDropAction(Qt::CopyAction);
            event->accept();
        }
    }

    void dropEvent(QDropEvent *event) override {
        const auto *data = event->mimeData();
        if (!offered(data) || !(event->possibleActions() & Qt::CopyAction)) return;
        const auto id = data->hasFormat(taskId) ? data->data(taskId) : QByteArray();
        QJsonObject response = route;
        if (id.size() <= 38 && !QUuid(id).isNull())
            response.insert("task", QUuid(id).toString());
        if (data->hasFormat(taskUrl)) {
            const auto launcher = data->data(taskUrl);
            if (launcher.size() < 4096) response.insert("launcher", QString::fromUtf8(launcher));
        }
        QJsonArray urls;
        for (const auto &url : data->urls()) {
            if (urls.size() >= 32) break;
            const auto encoded = url.toEncoded();
            if (encoded.size() < 4096 && (route.value("taskDrag").toBool() ||
                (url.isLocalFile() && url.path().endsWith(QStringLiteral(".txt"), Qt::CaseInsensitive))))
                urls.append(QString::fromUtf8(encoded));
        }
        response.insert("urls", urls);
        if (!response.contains("task") && !response.contains("launcher") && urls.isEmpty()) return;
        event->setDropAction(Qt::CopyAction);
        event->accept();
        const auto line = QJsonDocument(response).toJson(QJsonDocument::Compact) + '\n';
        std::fwrite(line.data(), 1, line.size(), stdout);
        std::fflush(stdout);
    }

public:
    explicit DropTarget(QScreen *screen, const QJsonObject &request)
        : QWidget(nullptr, Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus) {
        setAttribute(Qt::WA_TranslucentBackground);
        setAttribute(Qt::WA_ShowWithoutActivating);
        setAcceptDrops(true);
        winId();
        windowHandle()->setScreen(screen);
        auto *layer = LayerShellQt::Window::get(windowHandle());
        layer->setScreen(screen);
        layer->setLayer(LayerShellQt::Window::LayerOverlay);
        layer->setExclusiveZone(-1);
        layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        layer->setAnchors(LayerShellQt::Window::Anchors{LayerShellQt::Window::AnchorTop, LayerShellQt::Window::AnchorLeft});
        layer->setScope(QStringLiteral("kstage-drop"));
        updateRoute(request);
    }

    void updateRoute(const QJsonObject &request) {
        route = request;
        resize(route.value("w").toInt(), route.value("h").toInt());
        LayerShellQt::Window::get(windowHandle())->setMargins(
            QMargins(route.value("x").toInt(), route.value("y").toInt(), 0, 0));
    }
};
}

int main(int argc, char *argv[]) {
    qputenv("QT_WAYLAND_SHELL_INTEGRATION", "layer-shell");
    QApplication app(argc, argv);
    if (app.platformName() != QStringLiteral("wayland")) return 1;
    app.setQuitOnLastWindowClosed(false);
    QSocketNotifier input(STDIN_FILENO, QSocketNotifier::Read);
    QHash<QString, DropTarget *> targets;
    QByteArray buffer;
    QObject::connect(&input, &QSocketNotifier::activated, &app, [&] {
        char chunk[8192];
        const auto count = read(STDIN_FILENO, chunk, sizeof(chunk));
        if (count <= 0) return app.quit();
        buffer.append(chunk, count);
        qsizetype end;
        while ((end = buffer.indexOf('\n')) >= 0) {
            const auto request = QJsonDocument::fromJson(buffer.first(end)).object();
            buffer.remove(0, end + 1);
            const QString screenName = request.value("screen").toString();
            QScreen *screen = nullptr;
            for (auto *candidate : QGuiApplication::screens())
                if (candidate->name() == screenName) screen = candidate;
            const auto zones = request.value("zones").toArray();
            auto old = std::move(targets);
            targets.clear();
            if (screen && zones.size() <= 9) {
                for (const auto &value : zones) {
                    auto route = value.toObject();
                    const QRect rect(route.value("x").toInt(), route.value("y").toInt(),
                                     route.value("w").toInt(), route.value("h").toInt());
                    if (!QRect(QPoint(), screen->size()).contains(rect) || rect.isEmpty()) continue;
                    route.insert("screen", screenName);
                    route.insert("serial", request.value("serial"));
                    route.insert("taskDrag", request.value("taskDrag"));
                    const auto id = route.value("target").toString();
                    if (targets.contains(id)) continue;
                    auto *target = old.take(id);
                    if (target && target->windowHandle()->screen() != screen) {
                        delete target;
                        target = nullptr;
                    }
                    if (target) target->updateRoute(route);
                    else {
                        target = new DropTarget(screen, route);
                        target->show();
                    }
                    targets.insert(id, target);
                }
            }
            qDeleteAll(old);
        }
        if (buffer.size() > 8192) app.quit();
    });
    const int status = app.exec();
    qDeleteAll(targets);
    return status;
}
