// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

Loader {
    required property bool presented
    required property bool keepAlive
    // Panel construction and destruction can themselves change pending state.
    // Resolve the last intent after those synchronous signals have settled.
    active: false
    function reconcile() {
        const wanted = presented || keepAlive
        if (active !== wanted) active = wanted
    }
    onPresentedChanged: Qt.callLater(reconcile)
    onKeepAliveChanged: Qt.callLater(reconcile)
    Component.onCompleted: Qt.callLater(reconcile)
}
