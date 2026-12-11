import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Effects
import qs.Commons
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root
  moduleName: "itzam.panel"

  readonly property color foreground: bar ? bar.foreground : Commons.Color.foreground
  readonly property string fontFamily: bar ? bar.fontFamily : Style.font.family
  readonly property bool barHover: barMouse.containsMouse

  property bool popupOpen: false
  property bool isRunning: false
  property bool autoShowEnabled: true
  property string activeModelName: "Qwen 3.5 2B"
  property string runtimeState: "sleeping"
  property string triggerShortcut: "Super + Shift + R"

  function close() {
    popupOpen = false
  }

  function formatRuntimeState(raw) {
    if (!root.isRunning) return strings.t("status.offline")
    if (raw === "ready") return strings.t("engine.ready")
    if (raw === "starting") return strings.t("engine.starting")
    if (raw === "error") return strings.t("engine.error")
    return strings.t("engine.sleeping")
  }

  function sanitizeLabel(val, fallback) {
    var s = String(val || "").replace(/[\r\n\t]+/g, " ").trim()
    if (!s) return fallback
    return s.length > 48 ? s.slice(0, 48) + "…" : s
  }

  function refreshStatus() {
    if (statusProc.running) return
    statusProc.running = true
  }

  function sendCommand(cmd) {
    if (cmdProc.running) return
    cmdProc.command = [
      "python3",
      "-c",
      "import os,socket,sys; p=os.path.join(os.environ.get('XDG_RUNTIME_DIR') or '/tmp','itzam.sock'); s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); s.settimeout(0.5); s.connect(p); s.sendall((sys.argv[1]+chr(10)).encode()); s.shutdown(socket.SHUT_WR); d=s.recv(4096).decode('utf-8','ignore').strip(); s.close(); print(d)",
      cmd
    ]
    cmdProc.running = true
  }

  implicitWidth: root.vertical ? root.barSize : Style.bar.iconSlot
  implicitHeight: root.vertical ? Style.bar.iconSlot : root.barSize

  Translations {
    id: strings
    directory: Qt.resolvedUrl("i18n")
  }

  Process {
    id: statusProc
    command: [
      "python3",
      "-c",
      "import os,socket; p=os.path.join(os.environ.get('XDG_RUNTIME_DIR') or '/tmp','itzam.sock'); s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); s.settimeout(0.5); s.connect(p); s.sendall(b'status'+bytes([10])); s.shutdown(socket.SHUT_WR); d=s.recv(4096).decode('utf-8','ignore').strip(); s.close(); print(d)"
    ]
    stdout: SplitParser {
      onRead: function(line) {
        try {
          var parsed = JSON.parse(line)
          root.isRunning = parsed.running === true
          root.autoShowEnabled = parsed.enabled !== false && parsed.snoozed !== true
          root.activeModelName = root.sanitizeLabel(parsed.model_name, "Qwen 3.5 2B")
          root.runtimeState = root.sanitizeLabel(parsed.runtime_status, "sleeping").toLowerCase()
          root.triggerShortcut = root.sanitizeLabel(parsed.shortcut, "Super + Shift + R")
        } catch (e) {
          root.isRunning = false
        }
      }
    }
    onExited: function(exitCode) {
      if (exitCode !== 0) {
        root.isRunning = false
      }
    }
  }

  Process {
    id: cmdProc
    stdout: SplitParser {
      onRead: function(line) {
        if (line.indexOf("\"enabled\"") !== -1) {
          try {
            var parsed = JSON.parse(line)
            root.autoShowEnabled = parsed.enabled === true
          } catch (e) {}
        }
      }
    }
    onExited: function() {
      if (root.popupOpen) {
        root.refreshStatus()
      }
    }
  }

  // Bar icon: Itzam glyph tinted to Omarchy's active bar foreground
  Rectangle {
    anchors.centerIn: parent
    width: Math.min(parent.width, Style.bar.iconSlot)
    height: Math.min(parent.height, Style.bar.iconSlot)
    radius: Style.cornerRadius
    color: root.barHover || root.popupOpen ? Style.hoverFill : "transparent"

    Image {
      id: barMarkSource
      anchors.centerIn: parent
      width: Style.bar.iconSize
      height: Style.bar.iconSize
      fillMode: Image.PreserveAspectFit
      source: Qt.resolvedUrl("itzam-mark.png")
      sourceSize.width: Math.round(width * Screen.devicePixelRatio)
      sourceSize.height: Math.round(height * Screen.devicePixelRatio)
      visible: false
      layer.enabled: true
    }

    Rectangle {
      anchors.fill: barMarkSource
      color: root.foreground
      opacity: !root.isRunning || root.autoShowEnabled ? 1.0 : 0.45
      layer.enabled: true
      layer.effect: MultiEffect {
        maskEnabled: true
        maskSource: barMarkSource
        maskThresholdMin: 0.5
        maskSpreadAtMin: 1.0
      }
    }
  }

  MouseArea {
    id: barMouse
    anchors.fill: parent
    hoverEnabled: true
    acceptedButtons: Qt.LeftButton | Qt.RightButton
    cursorShape: Qt.PointingHandCursor
    onEntered: if (root.bar) root.bar.showTooltip(root, strings.t("tooltip"))
    onExited: if (root.bar) root.bar.hideTooltip(root)
    onClicked: {
      root.popupOpen = !root.popupOpen
      if (root.popupOpen) {
        root.refreshStatus()
      }
    }
  }

  PopupCard {
    id: popup
    anchorItem: root
    bar: root.bar
    owner: root
    open: root.popupOpen
    contentWidth: popup.fittedContentWidth(Style.space(296))
    contentHeight: popup.fittedContentHeight(contentColumn.implicitHeight)

    Column {
      id: contentColumn
      width: parent.width
      spacing: Style.space(8)

      // Brand header + live mode subtitle
      Item {
        width: parent.width
        implicitHeight: Style.space(38)

        Image {
          id: headerMarkSource
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          width: Style.space(22)
          height: Style.space(22)
          fillMode: Image.PreserveAspectFit
          source: Qt.resolvedUrl("itzam-mark.png")
          sourceSize.width: Math.round(width * Screen.devicePixelRatio)
          sourceSize.height: Math.round(height * Screen.devicePixelRatio)
          visible: false
          layer.enabled: true
        }

        Rectangle {
          id: headerMark
          anchors.fill: headerMarkSource
          color: Commons.Color.popups.text
          layer.enabled: true
          layer.effect: MultiEffect {
            maskEnabled: true
            maskSource: headerMarkSource
            maskThresholdMin: 0.5
            maskSpreadAtMin: 1.0
          }
        }

        Column {
          anchors.left: headerMark.right
          anchors.leftMargin: Style.space(10)
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          spacing: Style.space(2)

          Text {
            textFormat: Text.PlainText
            text: "itzam"
            color: Commons.Color.popups.text
            font.family: root.fontFamily
            font.pixelSize: Style.font.subtitle
            font.bold: true
            elide: Text.ElideRight
            width: parent.width
          }

          Text {
            textFormat: Text.PlainText
            text: !root.isRunning
              ? strings.t("status.offline")
              : (root.autoShowEnabled ? strings.t("status.active") : strings.t("status.paused"))
            color: !root.isRunning
              ? Qt.darker(Commons.Color.popups.text, 1.5)
              : (root.autoShowEnabled ? Commons.Color.accent : Qt.darker(Commons.Color.popups.text, 1.4))
            font.family: root.fontFamily
            font.pixelSize: Style.font.caption
            font.letterSpacing: 0.8
          }
        }
      }

      PanelSeparator {
        width: parent.width
      }

      // Labeled Auto-show HUD toggle row (whole row is clickable)
      Rectangle {
        visible: root.isRunning
        width: parent.width
        height: Style.spacing.popupRowHeight
        radius: Style.cornerRadius
        color: autoShowMouse.containsMouse ? Style.hoverFill : "transparent"

        Text {
          textFormat: Text.PlainText
          anchors.left: parent.left
          anchors.leftMargin: Style.spacing.controlPaddingX
          anchors.verticalCenter: parent.verticalCenter
          text: strings.t("row.autoShow")
          color: Commons.Color.popups.text
          font.family: root.fontFamily
          font.pixelSize: Style.font.body
        }

        ToggleSwitch {
          anchors.right: parent.right
          anchors.rightMargin: Style.spacing.controlPaddingX
          anchors.verticalCenter: parent.verticalCenter
          trackHeight: 18
          cursorPad: 0
          checked: root.autoShowEnabled
          interactive: false
        }

        MouseArea {
          id: autoShowMouse
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: {
            root.autoShowEnabled = !root.autoShowEnabled
            root.sendCommand("toggle-enabled")
          }
        }
      }

      // Status info rows
      Column {
        width: parent.width
        spacing: Style.space(6)

        Item {
          width: parent.width
          implicitHeight: Style.space(22)

          Text {
            textFormat: Text.PlainText
            anchors.left: parent.left
            anchors.leftMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: strings.t("row.model")
            color: Commons.Color.popups.text
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
          }

          Text {
            textFormat: Text.PlainText
            anchors.right: parent.right
            anchors.rightMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: root.activeModelName
            color: Qt.darker(Commons.Color.popups.text, 1.35)
            font.family: root.fontFamily
            font.pixelSize: Style.font.bodySmall
          }
        }

        Item {
          width: parent.width
          implicitHeight: Style.space(22)

          Text {
            textFormat: Text.PlainText
            anchors.left: parent.left
            anchors.leftMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: strings.t("row.engine")
            color: Commons.Color.popups.text
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
          }

          Text {
            textFormat: Text.PlainText
            anchors.right: parent.right
            anchors.rightMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: root.formatRuntimeState(root.runtimeState)
            color: root.runtimeState === "ready"
              ? Commons.Color.accent
              : Qt.darker(Commons.Color.popups.text, 1.35)
            font.family: root.fontFamily
            font.pixelSize: Style.font.bodySmall
          }
        }

        Item {
          width: parent.width
          implicitHeight: Style.space(22)

          Text {
            textFormat: Text.PlainText
            anchors.left: parent.left
            anchors.leftMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: strings.t("row.shortcut")
            color: Commons.Color.popups.text
            font.family: root.fontFamily
            font.pixelSize: Style.font.body
          }

          Text {
            textFormat: Text.PlainText
            anchors.right: parent.right
            anchors.rightMargin: Style.spacing.controlPaddingX
            anchors.verticalCenter: parent.verticalCenter
            text: root.triggerShortcut
            color: Qt.darker(Commons.Color.popups.text, 1.35)
            font.family: root.fontFamily
            font.pixelSize: Style.font.bodySmall
          }
        }
      }

      PanelSeparator {
        width: parent.width
      }

      // Quick actions
      Column {
        width: parent.width
        spacing: Style.space(2)

        PopupMenuRow {
          visible: root.isRunning
          text: strings.t("action.preview")
          onTriggered: {
            root.close()
            root.sendCommand("preview")
          }
        }

        PopupMenuRow {
          visible: root.isRunning && root.runtimeState === "ready"
          text: strings.t("action.unload")
          onTriggered: {
            root.close()
            root.sendCommand("unload")
          }
        }

        PopupMenuRow {
          visible: root.isRunning
          text: strings.t("action.settings")
          onTriggered: {
            root.close()
            root.sendCommand("settings")
          }
        }

        PopupMenuRow {
          visible: root.isRunning
          text: strings.t("action.quit")
          onTriggered: {
            root.close()
            root.sendCommand("quit")
          }
        }
      }
    }
  }
}
