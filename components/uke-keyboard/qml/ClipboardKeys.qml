pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import org.kde.kirigami as Kirigami

// A drawer keeps the input-method role. Never focus a TextField here or
// forward a search tap to the application that owns the real text input.
Item {
    id: pad
    objectName: "clipboard-keys"
    required property var sourceKeys
    property Item keyLayout
    required property string localeName
    property bool symbols: false
    signal append(string text)
    signal erase()

    function letters() {
        const rows = new Map()
        for (const key of sourceKeys) {
            if (!key || !key.parent || key.functionKey || !key.text || !key.text.trim())
                continue
            // The edge letters of Turkish Q are nested in spacer rows.
            let line = key.parent
            while (keyLayout && line.parent && line.parent !== keyLayout)
                line = line.parent
            if (!rows.has(line))
                rows.set(line, [])
            rows.get(line).push(key)
        }
        const ordered = Array.from(rows.values())
            .sort((a,b) => a[0].mapToItem(keyLayout,0,0).y - b[0].mapToItem(keyLayout,0,0).y)
            .map(row => row.sort((a,b) => a.mapToItem(keyLayout,0,0).x - b.mapToItem(keyLayout,0,0).x).map(k => k.text))
            .filter(row => row.length >= 4)
        if (ordered.length >= 3 && ordered.length <= 5)
            return ordered
        const fallback = localeName.startsWith("tr")
            ? ["qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç"] : ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        return fallback.map(line => Array.from(line))
    }

    readonly property var rows: (symbols
        ? ["1234567890", "#@%&*-+=()", ".,:;!?/_"].map(line => Array.from(line))
        : letters()).concat([[symbols ? "ABC" : "?123", " ", "⌫"]])
    readonly property real gap: Math.min(Kirigami.Units.smallSpacing, Math.max(1, height / 55))
    Repeater {
        model: pad.rows
        delegate: Item {
            id: line
            required property var modelData
            required property int index
            width: pad.width
            height: Math.max(1, (pad.height + pad.gap) / pad.rows.length - pad.gap)
            y: index * (height + pad.gap)
            readonly property bool actionRow: index === pad.rows.length - 1
            readonly property real unit: (width + pad.gap) / (actionRow ? 4 : modelData.length)
            Repeater {
                model: line.modelData
                delegate: Controls.Button {
                    id: keyButton
                    required property string modelData
                    required property int index
                    objectName: "clipboard-key-" + modelData
                    x: (line.actionRow && index === 2 ? 3 : index) * line.unit
                    width: Math.max(1, (line.actionRow && index === 1 ? 2 : 1) * line.unit - pad.gap)
                    height: line.height
                    padding: 0
                    focusPolicy: Qt.NoFocus
                    autoRepeat: line.actionRow && index === 2
                    Accessible.name: modelData === " " ? qsTr("Space")
                        : modelData === "⌫" ? qsTr("Backspace") : modelData
                    background: Rectangle {
                        radius: Math.min(Kirigami.Units.cornerRadius, height / 4, width / 4)
                        color: keyButton.down ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.10)
                    }
                    contentItem: Text {
                        text: keyButton.modelData === " " ? "␣" : keyButton.modelData
                        color: keyButton.down ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        font.pixelSize: Math.max(9, Math.min(19, height * 0.55, width * (line.actionRow ? 0.26 : 0.75)))
                    }
                    onClicked: {
                        if (line.actionRow && index === 0)
                            pad.symbols = !pad.symbols
                        else if (line.actionRow && index === 2)
                            pad.erase()
                        else
                            pad.append(modelData)
                    }
                }
            }
        }
    }
}
