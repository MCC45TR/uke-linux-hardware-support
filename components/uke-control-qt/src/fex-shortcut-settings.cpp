// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include "fex-shortcut.hpp"
#include <QtConcurrent/QtConcurrentRun>

namespace uq {
void Settings::addFexShortcut(const QString &name, const QString &application,
                              const QString &argumentLines, const QString &directory,
                              bool vulkan, bool terminal) {
    if (!topic_ || topic_->id != "fex-apps" || restricted_ || fixture_.enabled ||
        fexShortcut_.value("busy").toBool())
        return;

    connect(&fexShortcutJob_, &QFutureWatcher<QVariantMap>::finished, this, [this] {
        fexShortcut_ = fexShortcutJob_.result();
        emit fexShortcutChanged();
    }, Qt::SingleShotConnection);
    fexShortcut_ = {{"busy", true}};
    fexShortcutJob_.setFuture(QtConcurrent::run(createFexShortcut, name, application,
                                               argumentLines, directory, vulkan, terminal));
    emit fexShortcutChanged();
}
} // namespace uq
