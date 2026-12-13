// SPDX-License-Identifier: MIT
pragma Singleton
import QtQuick

QtObject {
    signal requested(int durationMs)

    function vibrate(durationMs: int) {
        requested(durationMs)
    }
}
