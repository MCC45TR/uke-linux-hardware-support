import QtQuick
import QtTest
import org.kde.plasma.private.mpris as Mpris
import "../../qml" as Keyboard

Item {
    width: 600
    height: 60
    QtObject {
        id: prefs
        property bool mediaTitle: true
        property bool mediaButtons: true
        property bool mediaSeek: true
    }
    QtObject {
        id: mock
        property int length: 120000000
        property real position: 50000000
        property int playbackStatus: Mpris.PlaybackStatus.Paused
        property string track: "Demo"
        property string artist: "Uke"
        property var calls: []
        property var play: () => { calls.push("play"); playbackStatus = Mpris.PlaybackStatus.Playing }
        property var pause: () => { calls.push("pause"); playbackStatus = Mpris.PlaybackStatus.Paused }
    }
    Keyboard.MediaStrip {
        id: strip
        width: parent.width
        preferences: prefs
        player: null
    }
    TestCase {
        name: "MediaStrip"
        when: windowShown
        function test_controls() {
            verify(!strip.visible)
            const player = {
                canPlay: true, canPause: true, canStop: true, canSeek: true,
                canGoPrevious: true, canGoNext: true, length: mock.length,
                position: mock.position, playbackStatus: mock.playbackStatus,
                track: mock.track, artist: mock.artist,
                Play: mock.play, Pause: mock.pause,
                Stop: () => mock.calls.push("stop"), Next: () => mock.calls.push("next"),
                Previous: () => mock.calls.push("previous"), updatePosition: () => {}
            }
            strip.player = player
            tryVerify(() => strip.visible)
            compare(findChild(strip, "media-title").text, "Uke — Demo")
            const toggle = findChild(strip, "media-toggle")
            toggle.clicked()
            strip.player = Object.assign({}, player, {playbackStatus: mock.playbackStatus})
            toggle.clicked()
            findChild(strip, "media-previous").clicked()
            findChild(strip, "media-next").clicked()
            findChild(strip, "media-stop").clicked()
            compare(mock.calls, ["play", "pause", "previous", "next", "stop"])
            const slider = findChild(strip, "media-seek")
            wait(50)
            mousePress(slider, slider.width / 2, slider.height / 2)
            mouseMove(slider, slider.width * 0.8, slider.height / 2, 30)
            mouseRelease(slider, slider.width * 0.8, slider.height / 2)
            verify(strip.player.position > 80000000)
            mousePress(slider, slider.width * 0.8, slider.height / 2)
            strip.player = Object.assign({}, player, {position: 4000000})
            mouseRelease(slider, slider.width / 4, slider.height / 2)
            compare(strip.player.position, 4000000)
            prefs.mediaTitle = prefs.mediaButtons = prefs.mediaSeek = false
            verify(!toggle.visible && !slider.visible && !findChild(strip, "media-title").visible)
            strip.player = null
            verify(!strip.visible)
        }
    }
}
