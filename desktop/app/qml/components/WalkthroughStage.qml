// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// The walkthrough's picture, on its first and last step: the phone and the PC
// with the comb between them, joined at the end. The steps between start with
// their title.
Rectangle {
    required property Item walkthrough

    property alias honeycombCanvas: honeycombCanvas
    visible: walkthrough.step === 0 || walkthrough.step === walkthrough.totalSteps - 1
    Layout.fillWidth: true
    Layout.preferredHeight: 96
    implicitWidth: 640
    implicitHeight: 96
    radius: Theme.radiusLg
    color: Theme.cardColor
    border.width: 1
    border.color: Theme.outlineVariant

    Canvas {
        id: honeycombCanvas
        anchors.fill: parent
        implicitWidth: 640
        implicitHeight: 96

        function drawHex(ctx, cx, cy, r) {
            ctx.beginPath()
            for (let i = 0; i < 6; i++) {
                let angle = (Math.PI / 3) * i - Math.PI / 6
                let px = cx + r * Math.cos(angle)
                let py = cy + r * Math.sin(angle)
                if (i === 0)
                    ctx.moveTo(px, py)
                else
                    ctx.lineTo(px, py)
            }
            ctx.closePath()
        }

        function drawStyledHex(ctx, cx, cy, r, fillStyle, strokeStyle, lineWidth) {
            drawHex(ctx, cx, cy, r)
            if (fillStyle) {
                ctx.fillStyle = fillStyle
                ctx.fill()
            }
            if (strokeStyle) {
                ctx.strokeStyle = strokeStyle
                ctx.lineWidth = lineWidth || 1.5
                ctx.stroke()
            }
        }

        function drawPhoneGlyph(ctx, cx, cy, color) {
            ctx.strokeStyle = color
            ctx.lineWidth = 1.8
            ctx.beginPath()
            ctx.roundedRect(cx - 9, cy - 15, 18, 30, 3, 3)
            ctx.stroke()
            ctx.fillStyle = color
            ctx.beginPath()
            ctx.arc(cx, cy + 10, 1.4, 0, Math.PI * 2)
            ctx.fill()
        }

        function drawPcGlyph(ctx, cx, cy, color) {
            ctx.strokeStyle = color
            ctx.lineWidth = 1.8
            ctx.beginPath()
            ctx.roundedRect(cx - 16, cy - 13, 32, 21, 3, 3)
            ctx.stroke()
            ctx.beginPath()
            ctx.moveTo(cx - 7, cy + 13)
            ctx.lineTo(cx + 7, cy + 13)
            ctx.moveTo(cx, cy + 8)
            ctx.lineTo(cx, cy + 13)
            ctx.stroke()
        }

        function drawCheckGlyph(ctx, cx, cy, scale, color) {
            ctx.strokeStyle = color
            ctx.lineWidth = 2.2
            ctx.lineCap = "round"
            ctx.lineJoin = "round"
            ctx.beginPath()
            ctx.moveTo(cx - 6 * scale, cy + 0.5 * scale)
            ctx.lineTo(cx - 1.5 * scale, cy + 5 * scale)
            ctx.lineTo(cx + 6.5 * scale, cy - 4.5 * scale)
            ctx.stroke()
        }

        onPaint: {
            let ctx = getContext("2d")
            ctx.reset()
            let w = width
            let h = height
            let cy = h / 2
            let cx = w / 2

            let primaryHex = Theme.primary.toString()
            let primarySoft = Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.18).toString()
            let primaryGlow = Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.32).toString()
            let surfaceCell = Theme.surfaceContainerHigh.toString()

            if (walkthrough.step === 0) {
                // Step 0: Phone hex + glowing honeycomb bridge + PC hex
                ctx.strokeStyle = primaryGlow
                ctx.lineWidth = 2.0
                ctx.beginPath()
                ctx.moveTo(cx - 60, cy)
                ctx.lineTo(cx + 60, cy)
                ctx.stroke()

                drawStyledHex(ctx, cx - 88, cy, 32, primarySoft, primaryHex, 2.0)
                drawPhoneGlyph(ctx, cx - 88, cy, primaryHex)

                drawStyledHex(ctx, cx, cy, 18, surfaceCell, primaryHex, 1.8)
                drawStyledHex(ctx, cx, cy, 7, primaryHex, primaryHex, 1.0)

                drawStyledHex(ctx, cx + 88, cy, 32, primarySoft, primaryHex, 2.0)
                drawPcGlyph(ctx, cx + 88, cy, primaryHex)
            } else {
                // Step 6: Phone + PC linked into completed honeycomb check cell
                ctx.strokeStyle = primaryHex
                ctx.lineWidth = 2.2
                ctx.beginPath()
                // Up to the cells, not over the glyphs in them.
                ctx.moveTo(cx - 50, cy)
                ctx.lineTo(cx + 50, cy)
                ctx.stroke()

                drawStyledHex(ctx, cx - 76, cy, 30, primarySoft, primaryHex, 2.0)
                drawPhoneGlyph(ctx, cx - 76, cy, primaryHex)

                drawStyledHex(ctx, cx, cy, 24, primaryHex, primaryHex, 2.0)
                drawCheckGlyph(ctx, cx, cy, 1.05, Theme.primaryContent.toString())

                drawStyledHex(ctx, cx + 76, cy, 30, primarySoft, primaryHex, 2.0)
                drawPcGlyph(ctx, cx + 76, cy, primaryHex)
            }
        }
    }
}
