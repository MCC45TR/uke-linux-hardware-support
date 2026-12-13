import QtQuick

// Reserve the category strip while its plugin loads so that the first
// visible glyphs occupy the same cells as their placeholders.
QtObject {
    required property real width
    required property real height
    required property bool compact
    property bool hasStrip: true
    property bool quick: true
    property int quickCount: 24
    readonly property int tabSize: compact ? Math.min(height, 40) : Math.min(40, Math.floor(height * 0.32))
    readonly property int inset: hasStrip ? tabSize + 2 : 0
    readonly property int left: compact ? inset : 0
    readonly property int top: compact ? 0 : inset
    readonly property int columns: Math.max(1, Math.floor((width - left) / (!compact && quick ? 49 : 42)))
    readonly property int rows: compact ? 1 : Math.max(1, Math.min(quick ? Math.ceil(quickCount / columns)
        : Infinity, Math.floor((height - top) / 40)))
    readonly property int cellWidth: Math.max(1, Math.floor((width - left) / columns))
    readonly property int cellHeight: Math.max(1, Math.floor((height - top) / rows))

    function revealAt(index, progress) {
        if (progress >= 1)
            return 1
        const offset = compact ? index / columns : Math.floor(index / columns) / rows
        return Math.max(0, Math.min(1, 2 * progress - offset))
    }
}
