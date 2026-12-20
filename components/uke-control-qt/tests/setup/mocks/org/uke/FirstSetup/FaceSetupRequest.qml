// SPDX-License-Identifier: MIT
import QtQml
QtObject {
    objectName: "request"
    property bool available: true
    property bool allow: true
    property string account: "stale"
    function save(value) {
        if (allow) account = value
        return allow
    }
}
