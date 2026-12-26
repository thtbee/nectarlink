// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// How far the PC's screen is zoomed in on the iPhone: `scale` (1 is the whole screen) and the
/// picture's shift as a share of its unzoomed size, so it keeps its place when the iPhone turns.
struct PictureZoom: Equatable, Sendable {
    var scale: Double = 1
    var x: Double = 0
    var y: Double = 0

    var isZoomed: Bool { scale > 1 }
}

/// A place on the PC's screen: 0 at the left or top, 1 at the right or bottom.
struct ScreenPoint: Equatable, Sendable {
    var x: Double
    var y: Double

    static let middle = ScreenPoint(x: 0.5, y: 0.5)
}

/// Where the PC's picture is in a view, and what's under a finger.
///
/// `frame` is the whole picture unzoomed, fitted into the view. A zoomed one fills the view
/// where it's bigger than it, black sides included.
struct PictureMath: Equatable, Sendable {
    var view: CGSize
    /// The picture's width by its height.
    var aspect: Double

    static let most = 5.0
    /// Below this a zoom goes back to the whole screen.
    private static let snap = 1.03
    /// The pointer stays this far, as a share of the view, from the edge of a zoomed picture.
    private static let margin = 0.1

    init(view: CGSize, aspect: Double) {
        self.view = CGSize(width: max(view.width, 1), height: max(view.height, 1))
        self.aspect = aspect.isFinite && aspect > 0 ? aspect : 16.0 / 9
    }

    var frame: CGRect {
        let width = min(view.width, view.height * aspect)
        let height = min(view.height, width / aspect)
        return CGRect(x: (view.width - width) / 2, y: (view.height - height) / 2, width: width, height: height)
    }

    /// Where the zoomed picture is drawn.
    func rect(_ zoom: PictureZoom) -> CGRect {
        let frame = frame
        guard zoom.isZoomed else { return frame }
        return CGRect(
            x: frame.minX + zoom.x * frame.width, y: frame.minY + zoom.y * frame.height,
            width: frame.width * zoom.scale, height: frame.height * zoom.scale
        )
    }

    func touchesPicture(_ point: CGPoint, _ zoom: PictureZoom) -> Bool {
        CGRect(origin: .zero, size: view).contains(point) && rect(zoom).contains(point)
    }

    /// The PC's point under a finger; beside the picture, the nearest one on its edge.
    func point(under finger: CGPoint, _ zoom: PictureZoom) -> ScreenPoint {
        let rect = rect(zoom)
        return ScreenPoint(x: Self.share((finger.x - rect.minX) / rect.width), y: Self.share((finger.y - rect.minY) / rect.height))
    }

    func place(of point: ScreenPoint, _ zoom: PictureZoom) -> CGPoint {
        let rect = rect(zoom)
        return CGPoint(x: rect.minX + point.x * rect.width, y: rect.minY + point.y * rect.height)
    }

    // MARK: Zoom

    /// `zoom` after a pinch: `factor` times bigger around `focus`, where the fingers' middle was,
    /// and moved by `pan`. What's under the fingers stays under them.
    func pinched(_ zoom: PictureZoom, focus: CGPoint, factor: Double, pan: CGVector) -> PictureZoom {
        let frame = frame
        let scale = min(max(zoom.scale * (factor.isFinite && factor > 0 ? factor : 1), 1), Self.most)
        guard scale >= Self.snap else { return PictureZoom() }
        func shift(_ focus: Double, _ start: Double, _ size: Double, _ old: Double, _ pan: Double) -> Double {
            let under = (focus - start - old * size) / zoom.scale
            return (focus + pan - start - under * scale) / size
        }
        return kept(PictureZoom(
            scale: scale,
            x: shift(focus.x, frame.minX, frame.width, zoom.x, pan.dx),
            y: shift(focus.y, frame.minY, frame.height, zoom.y, pan.dy)
        ))
    }

    /// `zoom` moved the least, so the picture covers the view on each side it's bigger than it,
    /// and stands in its middle on a side it's smaller.
    func kept(_ zoom: PictureZoom) -> PictureZoom {
        guard zoom.isZoomed else { return PictureZoom() }
        let frame = frame
        func axis(_ shift: Double, _ start: Double, _ size: Double, _ room: Double) -> Double {
            let length = zoom.scale * size
            guard length >= room else { return ((room - length) / 2 - start) / size }
            return min(max(shift, (room - length - start) / size), -start / size)
        }
        return PictureZoom(
            scale: zoom.scale, x: axis(zoom.x, frame.minX, frame.width, view.width),
            y: axis(zoom.y, frame.minY, frame.height, view.height)
        )
    }

    // MARK: The pointer

    /// Moves the pointer by a finger's way on the glass: as far on the picture as the finger went,
    /// times `speed`.
    func moved(_ pointer: ScreenPoint, by way: CGVector, _ zoom: PictureZoom, speed: Double) -> ScreenPoint {
        let rect = rect(zoom)
        let speed = speed.isFinite && speed > 0 ? speed : 1
        return ScreenPoint(x: Self.share(pointer.x + way.dx * speed / rect.width), y: Self.share(pointer.y + way.dy * speed / rect.height))
    }

    /// `zoom` moved so the pointer stays in view, a little away from the edges.
    func following(_ pointer: ScreenPoint, _ zoom: PictureZoom) -> PictureZoom {
        guard zoom.isZoomed else { return zoom }
        let place = place(of: pointer, zoom)
        let frame = frame
        func correction(_ place: Double, _ room: Double) -> Double {
            let margin = room * Self.margin
            return place < margin ? margin - place : place > room - margin ? room - margin - place : 0
        }
        var next = zoom
        next.x += correction(place.x, view.width) / frame.width
        next.y += correction(place.y, view.height) / frame.height
        return kept(next)
    }

    /// The pointer brought into what a zoomed picture shows.
    func visible(_ pointer: ScreenPoint, _ zoom: PictureZoom) -> ScreenPoint {
        guard zoom.isZoomed else { return pointer }
        let least = point(under: .zero, zoom), most = point(under: CGPoint(x: view.width, y: view.height), zoom)
        return ScreenPoint(x: min(max(pointer.x, least.x), most.x), y: min(max(pointer.y, least.y), most.y))
    }

    private static func share(_ value: Double) -> Double { value.isFinite ? min(max(value, 0), 1) : 0 }
}
