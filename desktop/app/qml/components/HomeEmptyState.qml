// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// What a phone's Home shows when every card is hidden: reset, or add cards.
Item {
    required property HomeLayoutController arrange
    required property HomeGrid grid
    required property HomeGallerySheet gallerySheet
}
