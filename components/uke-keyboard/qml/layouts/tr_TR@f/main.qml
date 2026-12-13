import QtQuick
import QtQuick.VirtualKeyboard
import QtQuick.VirtualKeyboard.Components

KeyboardLayout {
    inputMode: InputEngine.InputMode.Latin
    keyWeight: 160

    KeyboardRow {
        Repeater {
            model: ["f", "g", "ğ", "ı", "o", "d", "r", "n", "h", "p", "q", "w"]
            delegate: Key {
                required property string modelData
                text: modelData
            }
        }
    }

    KeyboardRow {
        Key {
            text: "u"
            alternativeKeys: "uû"
        }
        Key {
            text: InputContext.uppercase ? "İ" : "i"
            alternativeKeys: "iîı"
        }
        Key { text: "e" }
        Key {
            text: "a"
            alternativeKeys: "aâ"
        }
        Repeater {
            model: ["ü", "t", "k", "m", "l", "y", "ş", "x"]
            delegate: Key {
                required property string modelData
                text: modelData
            }
        }
    }

    KeyboardRow {
        ShiftKey { weight: 200 }
        Repeater {
            model: ["j", "ö", "v", "c", "ç", "z", "s", "b", ".", ","]
            delegate: Key {
                required property string modelData
                text: modelData
            }
        }
        BackspaceKey { weight: 200 }
    }

    KeyboardRow {
        SymbolModeKey { weight: 200 }
        ChangeLanguageKey {}
        SpaceKey { weight: 1160 }
        HideKeyboardKey {}
        EnterKey { weight: 200 }
    }
}
