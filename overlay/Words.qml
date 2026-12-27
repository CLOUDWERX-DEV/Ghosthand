import QtQuick
import QtQuick.Layouts

// The words at the ring in a conversation: what it heard, what it's doing, what it says, what it wants to know. Above the ring, because menus
// open below it, and beside it at an edge. Two lines at most. No movement of its own: the program behind it is reading the screen.
Rectangle {
    id: words
    property real cx: 0
    property real cy: 0
    property real areaWidth: 0
    property real areaHeight: 0
    property real gap: Math.round(24 * Theme.scale)
    readonly property string kind: Gate.wordsKind
    readonly property bool asks: kind === "ask"
    readonly property bool quietKind: kind === "heard" || kind === "step"
    readonly property color tone: kind === "trouble" ? Theme.danger : asks ? Theme.warn : Theme.accent
    readonly property real most: Math.min(Math.round((quietKind ? 300 : 380) * Theme.scale * Gate.wordsSize), Math.max(120, areaWidth - 16))
    readonly property bool below: cy - gap - height < 8

    visible: Gate.wordsOn
    x: Math.max(8, Math.min(areaWidth - width - 8, cx - Math.round(14 * Theme.scale))) - cx
    y: (below ? gap : -gap - height)
    width: Math.min(most, row.implicitWidth + Math.round(24 * Theme.scale))
    height: col.implicitHeight + Math.round(14 * Theme.scale)
    radius: Math.min(height / 2, Math.round(14 * Theme.scale))
    color: Theme.surface
    border.width: 1
    border.color: Qt.alpha(tone, asks || kind === "trouble" ? 0.9 : 0.45)

    // The thread to the ring.
    Rectangle {
        width: 2; height: words.gap - Math.round(17 * Theme.scale)
        x: Math.max(words.radius, Math.min(words.width - words.radius, -words.x)) - 1
        y: words.below ? -height : words.height
        color: Qt.alpha(words.tone, 0.7)
        visible: Gate.ringOn
    }

    RowLayout {
        id: row
        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: Math.round(12 * Theme.scale); rightMargin: Math.round(12 * Theme.scale) }
        spacing: Math.round(8 * Theme.scale)
        Rectangle {
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: Math.round(text.font.pixelSize * 0.42)
            implicitWidth: Math.round(6 * Theme.scale); implicitHeight: implicitWidth; radius: width / 2
            color: words.kind === "heard" ? Theme.muted : words.tone
        }
        ColumnLayout {
            id: col
            Layout.fillWidth: true
            spacing: 1
            Text {
                id: text
                Layout.fillWidth: true
                textFormat: Text.PlainText
                wrapMode: words.kind === "heard" ? Text.NoWrap : Text.Wrap
                maximumLineCount: words.quietKind ? 1 : 2
                // what's being said matters at its end, everything else at its start
                elide: words.kind === "heard" ? Text.ElideLeft : Text.ElideRight
                font.family: Theme.font
                font.pixelSize: Math.round((words.quietKind ? 12 : 13) * Theme.scale * Gate.wordsSize)
                font.weight: words.quietKind ? Font.Normal : Font.DemiBold
                color: words.quietKind ? Theme.muted : Theme.text
                text: Gate.wordsText
            }
            Text {
                visible: words.asks
                Layout.fillWidth: true
                elide: Text.ElideRight
                font.family: Theme.font; font.pixelSize: Math.round(11 * Theme.scale * Gate.wordsSize)
                color: words.tone
                text: qsTr("Say yes or no")
            }
        }
    }
}
