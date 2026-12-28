import QtQuick

CommitProbe {
    firstText: "Ğ"
    expectedText: "Ğğ"
    acknowledgeFirstKey: true
}
