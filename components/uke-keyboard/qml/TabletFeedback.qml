pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia

Loader {
    id: feedback
    property int level: 35
    MediaDevices { id: devices }
    readonly property var speaker: Array.from(devices.audioOutputs).find(device =>
        String(device.id) === "alsa_output.platform-sound-uke.HiFi__Speaker__sink")
    readonly property bool ready: !!speaker && item?.status === SoundEffect.Ready
    active: !!speaker
    sourceComponent: SoundEffect {
        audioDevice: feedback.speaker
        volume: feedback.level / 100
        source: "key-feedback.wav"
    }
    function play() {
        if (ready && level > 0 && String(item.audioDevice.id) === String(speaker.id))
            item.play()
    }
}
