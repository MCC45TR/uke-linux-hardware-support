pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.plasma.private.mpris as Mpris

RowLayout {
    id: bar
    property var preferences: null
    readonly property Mpris.Mpris2Model players: Mpris.Mpris2Model {}
    property var player: players.currentPlayer
    readonly property bool playing: player?.playbackStatus === Mpris.PlaybackStatus.Playing
    readonly property real length: Math.max(0, player?.length ?? 0)
    readonly property bool seekable: !!player?.canSeek && length > 0
    spacing: 2
    visible: !!player
    component Transport: Controls.ToolButton {
        focusPolicy: Qt.NoFocus
        display: Controls.AbstractButton.IconOnly
        Layout.preferredWidth: 34
        icon.width: 20
        icon.height: 20
        Accessible.name: text
        visible: !!bar.preferences?.mediaButtons
    }
    Controls.Label {
        objectName: "media-title"
        visible: !!bar.preferences?.mediaTitle
        textFormat: Text.PlainText
        text: [bar.player?.artist,bar.player?.track].filter(Boolean).join(" — ") || bar.player?.identity || ""
        elide: Text.ElideRight
        Layout.fillWidth: true
        Layout.minimumWidth: 0
        Layout.preferredWidth: 160
    }
    Transport {
        objectName: "media-previous"
        icon.name: "media-skip-backward"
        text: qsTr("Previous")
        enabled: !!bar.player?.canGoPrevious
        onClicked: bar.player?.Previous()
    }
    Transport {
        objectName: "media-toggle"
        icon.name: bar.playing ? "media-playback-pause" : "media-playback-start"
        text: bar.playing ? qsTr("Pause") : qsTr("Play")
        enabled: bar.playing ? !!bar.player?.canPause : !!bar.player?.canPlay
        onClicked: {
            if (bar.playing) bar.player?.Pause()
            else bar.player?.Play()
        }
    }
    Transport {
        objectName: "media-stop"
        icon.name: "media-playback-stop"
        text: qsTr("Stop")
        enabled: !!bar.player?.canStop
        onClicked: bar.player?.Stop()
    }
    Transport {
        objectName: "media-next"
        icon.name: "media-skip-forward"
        text: qsTr("Next")
        enabled: !!bar.player?.canGoNext
        onClicked: bar.player?.Next()
    }
    Controls.Slider {
        id: seek
        objectName: "media-seek"
        Layout.fillWidth: true
        Layout.minimumWidth: 60
        Layout.preferredWidth: 140
        visible: !!bar.preferences?.mediaSeek
        enabled: bar.seekable
        Accessible.name: qsTr("Seek bar")
        focusPolicy: Qt.NoFocus
        from: 0
        to: Math.max(1, bar.length)
        property var owner: null
        property string track
        property real origin: 0
        property real started: 0
        function sync() {
            started = Date.now()
            origin = Math.max(0, bar.player?.position ?? 0)
            if (!pressed) value = origin
        }
        onPressedChanged: {
            if (pressed) {
                owner = bar.player
                track = bar.player?.track ?? ""
            } else {
                if (owner && owner === bar.player && bar.seekable && track === owner.track) {
                    origin = Math.round(value)
                    started = Date.now()
                    owner.position = origin
                } else {
                    sync()
                }
                owner = null
            }
        }
        Connections {
            target: bar.player?.positionChanged ? bar.player : null
            ignoreUnknownSignals: true
            function onPositionChanged() { seek.sync() }
            function onTrackChanged() { seek.owner = null; seek.sync() }
            function onPlaybackStatusChanged() { bar.player?.updatePosition(); seek.sync() }
            function onRateChanged() { bar.player?.updatePosition() }
        }
        // MPRIS position is sampled on player events. Advance locally only
        // while the scrubber is visible, without polling the session bus.
        Timer {
            interval: 1000
            repeat: true
            running: seek.visible && !seek.pressed && bar.playing && bar.seekable
            onTriggered: seek.value = seek.origin + Math.max(0, Date.now() - seek.started) * 1000 * (bar.player?.rate ?? 1)
        }
        onVisibleChanged: if (visible) { sync(); bar.player?.updatePosition() }
        Component.onCompleted: sync()
    }
    onPlayerChanged: if (seek) { seek.owner = null; seek.sync(); player?.updatePosition() }
}
