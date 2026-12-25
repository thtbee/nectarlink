// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import SwiftUI
import UIKit

/// The field that types on the PC. It keeps what was typed since the last Return, so the keyboard
/// can correct words, stay on its page of signs, and has something to delete; every change goes
/// over as keys. Characters still being composed (Chinese, Japanese, Korean) wait until they're
/// picked.
struct TypingField: UIViewRepresentable {
    @Binding var isTyping: Bool
    /// The Ctrl, Alt, Shift and Win that are on, for the next key.
    @Binding var modifiers: [KeyModifier]
    /// Goes up when typed text didn't arrive: the field starts over.
    var lost: Int
    var label: String
    var font: UIFont
    var textColor: Color
    var send: @MainActor ([RemoteInput]) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> TypingTextView {
        let view = TypingTextView()
        view.delegate = context.coordinator
        view.onEmptyBackspace = { [coordinator = context.coordinator] in coordinator.key("backspace") }
        view.backgroundColor = .clear
        view.textContainerInset = UIEdgeInsets(top: 11, left: 8, bottom: 11, right: 8)
        view.autocapitalizationType = .none
        // What's typed must reach the PC as it was typed.
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.smartInsertDeleteType = .no
        view.inlinePredictionType = .no
        view.returnKeyType = .default
        view.adjustsFontForContentSizeCategory = true
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.accessibilityIdentifier = "remote.typing"
        return view
    }

    func updateUIView(_ view: TypingTextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.field = self
        view.font = font
        view.textColor = UIColor(textColor)
        view.accessibilityLabel = label
        if coordinator.lost != lost {
            coordinator.lost = lost
            coordinator.startOver(view)
        }
        if isTyping, !view.isFirstResponder {
            Task { @MainActor in view.becomeFirstResponder() }
        } else if !isTyping, view.isFirstResponder {
            Task { @MainActor in view.resignFirstResponder() }
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: TypingTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite else { return nil }
        let wanted = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(max(wanted, 44), 110))
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var field: TypingField
        var lost: Int
        /// What the PC has of the field.
        private var known = ""

        init(_ field: TypingField) {
            self.field = field
            lost = field.lost
        }

        func textViewDidBeginEditing(_ view: UITextView) {
            if !field.isTyping { field.isTyping = true }
        }

        func textViewDidEndEditing(_ view: UITextView) {
            if field.isTyping { field.isTyping = false }
        }

        func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            guard view.markedTextRange == nil else { return true }
            if text == "\n" {
                key("enter")
                startOver(view)
                return false
            }
            // Ctrl+C and the like: a shortcut, not text, so it stays out of the field.
            if !field.modifiers.isEmpty, range.length == 0, let letter = Self.shortcutKey(text) {
                key(letter)
                return false
            }
            return true
        }

        func textViewDidChange(_ view: UITextView) {
            guard view.markedTextRange == nil else { return }
            let text = view.text ?? ""
            let diff = TypingDiff(from: known, to: text)
            known = text
            var inputs: [RemoteInput] = []
            for index in 0..<diff.backspaces {
                inputs.append(.key("backspace", index == 0 ? field.modifiers : []))
            }
            inputs += RemoteText.inputs(for: diff.added)
            guard !inputs.isEmpty else { return }
            field.send(inputs)
            if !field.modifiers.isEmpty { field.modifiers = [] }
        }

        /// Presses `name` with the modifiers that are on, which then go off.
        func key(_ name: String) {
            field.send([.key(name, field.modifiers)])
            if !field.modifiers.isEmpty { field.modifiers = [] }
        }

        func startOver(_ view: UITextView) {
            known = ""
            view.text = ""
            view.invalidateIntrinsicContentSize()
        }

        /// A letter or digit as the key it is, or nil for anything a PC has no plain key for.
        static func shortcutKey(_ text: String) -> String? {
            let lower = text.lowercased()
            guard lower.unicodeScalars.count == 1, let scalar = lower.unicodeScalars.first,
                  ("a"..."z").contains(scalar) || ("0"..."9").contains(scalar) else { return nil }
            return lower
        }
    }
}

final class TypingTextView: UITextView {
    var onEmptyBackspace: () -> Void = {}

    /// With nothing typed here, Backspace still deletes on the PC.
    override func deleteBackward() {
        if text.isEmpty { onEmptyBackspace() }
        super.deleteBackward()
    }
}
