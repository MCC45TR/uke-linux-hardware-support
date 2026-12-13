// SPDX-License-Identifier: MIT
// Exercise the same dialog and save handler as the interactive executable.
#include <QApplication>
#include <QCheckBox>
#include <QDialogButtonBox>
#include <QPushButton>
#include <QSpinBox>
#include <QTabWidget>
#include <QTimer>

int stageSettings();
int main(int argc, char **argv) {
    QApplication app(argc, argv);
    if (qEnvironmentVariable("WAYLAND_DISPLAY") != "uke-stage-settings-test" ||
        !qEnvironmentVariableIsSet("UKE_STAGE_PRIVATE_SESSION")) return 2;
    QTimer::singleShot(150, [] {
        auto *dialog = QApplication::activeModalWidget();
        if (!dialog) qFatal("Missing settings dialog");
        auto *tabs = dialog->findChild<QTabWidget *>();
        if (!tabs || tabs->count() != 3) qFatal("Missing settings pages");
        dialog->findChild<QCheckBox *>("Enabled")->setChecked(qEnvironmentVariableIsSet("UKE_STAGE_ENABLE"));
        dialog->findChild<QCheckBox *>("Flat")->setChecked(false);
        dialog->findChild<QCheckBox *>("Motion")->setChecked(true);
        dialog->findChild<QSpinBox *>("PreviewScale")->setValue(120);
        dialog->findChild<QSpinBox *>("MaxGroups")->setValue(4);
        dialog->findChild<QSpinBox *>("TransitionMs")->setValue(210);
        dialog->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Save)->click();
    });
    return stageSettings();
}
