import QtQuick
import org.kde.plasma.private.keyboardindicator as Indicator

QtObject {
    readonly property Indicator.KeyState caps: Indicator.KeyState { key: Qt.Key_CapsLock }
    readonly property Indicator.KeyState num: Indicator.KeyState { key: Qt.Key_NumLock }
    readonly property Indicator.KeyState scroll: Indicator.KeyState { key: Qt.Key_ScrollLock }
    readonly property int mask: (caps.locked ? 1 : 0) | (num.locked ? 2 : 0) | (scroll.locked ? 4 : 0)
}
