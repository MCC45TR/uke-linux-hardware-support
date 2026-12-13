// SPDX-License-Identifier: MIT
// Exercise the same dialog and save handler as the interactive executable.
#include <QApplication>
#include <QCheckBox>
#include <QDialogButtonBox>
#include <QPushButton>
#include <QTimer>

int stageSettings();
int main(int argc, char **argv) {
    QApplication app(argc, argv);
    if (qEnvironmentVariable("WAYLAND_DISPLAY") != "uke-stage-settings-test" ||
        !qEnvironmentVariableIsSet("UKE_STAGE_PRIVATE_SESSION")) return 2;
    QTimer::singleShot(150, [] {
        auto *dialog = QApplication::activeModalWidget();
        if (!dialog) qFatal("Missing settings dialog");
        const auto choices = dialog->findChildren<QCheckBox *>();
        if (choices.size() != 6) qFatal("Unexpected settings list");
        choices.first()->setChecked(qEnvironmentVariableIsSet("UKE_STAGE_ENABLE"));
        choices.last()->setChecked(true);
        dialog->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Save)->click();
    });
    return stageSettings();
}
