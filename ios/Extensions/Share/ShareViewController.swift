// SPDX-License-Identifier: GPL-3.0-or-later
import UIKit

/// Sending from another app: closes at once, until there is an outbox to put things in.
final class ShareViewController: UIViewController {
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        extensionContext?.cancelRequest(withError: CocoaError(.featureUnsupported))
    }
}
