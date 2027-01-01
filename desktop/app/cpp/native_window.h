// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickWindow>

#include <atomic>
#include <memory>
#include <vector>

// Takes a held window's cloak off from a thread of its own (native_window.cpp).
struct CloakGuard;

// A top-level window drawn edge to edge: the app draws its own title bar and
// caption buttons, while Windows keeps the native behaviors (dragging,
// double-click to maximize, Aero Snap, the system menu, and the Snap Layouts
// flyout on the maximize button). Optionally shows the Windows 11 Mica
// backdrop behind transparent content.
class NativeWindow : public QQuickWindow
{
    Q_OBJECT
    QML_ELEMENT

    // Show Mica behind transparent areas.
    Q_PROPERTY(bool backdrop READ backdrop WRITE setBackdrop NOTIFY backdropChanged)
    // Use Windows 11 Desktop Acrylic (DWMSBT_TRANSIENTWINDOW) when backdrop is active (for Liquid Glass theme).
    Q_PROPERTY(bool acrylic READ acrylic WRITE setAcrylic NOTIFY acrylicChanged)
    // Use Mica Alt (DWMSBT_TABBEDWINDOW), more of the wallpaper's color, when
    // backdrop is active and acrylic isn't (a Fluent choice).
    Q_PROPERTY(bool micaAlt READ micaAlt WRITE setMicaAlt NOTIFY micaAltChanged)
    // Dark backdrop tint and window border.
    Q_PROPERTY(bool darkFrame READ darkFrame WRITE setDarkFrame NOTIFY darkFrameChanged)
    // The theme's surface, which the window shows on Linux and the Mac until
    // its first frame. Without one, Bloom's.
    Q_PROPERTY(QColor surfaceColor READ surfaceColor WRITE setSurfaceColor NOTIFY surfaceColorChanged)
    // Height of the draggable title strip, in logical pixels.
    Q_PROPERTY(qreal captionHeight READ captionHeight WRITE setCaptionHeight NOTIFY captionHeightChanged)
    // The app's maximize button. Windows treats it as the system maximize
    // button (Snap Layouts), so its mouse input arrives here, not in QML:
    // QML styles it from `maximizeHovered` and `maximizePressed`.
    Q_PROPERTY(QQuickItem *maximizeButton READ maximizeButton WRITE setMaximizeButton NOTIFY maximizeButtonChanged)
    Q_PROPERTY(bool maximizeHovered READ maximizeHovered NOTIFY maximizeStateChanged)
    Q_PROPERTY(bool maximizePressed READ maximizePressed NOTIFY maximizeStateChanged)
    // Whether Windows can draw Mica/Acrylic behind the window (Windows 11,
    // build 22621 and later). Elsewhere the window must stay opaque.
    Q_PROPERTY(bool systemBackdropSupported READ systemBackdropSupported CONSTANT)
    // Whether this OS build supports excluding windows from screen capture.
    Q_PROPERTY(bool hideFromScreenCaptureSupported READ hideFromScreenCaptureSupported CONSTANT)
    // Windows draws with its software renderer (no working graphics driver):
    // every frame costs CPU, so motion and blur should stay off.
    Q_PROPERTY(bool softwareRendering READ softwareRendering NOTIFY softwareRenderingChanged)
    // While set, a close (the close button, Alt+F4, the taskbar) is held back
    // and `closeBlocked` lets QML decide: ask first, quit, or close after all
    // (with the guard off). Never once the app or the session is ending, so
    // logoff and shutdown aren't held up.
    Q_PROPERTY(bool closeGuard READ closeGuard WRITE setCloseGuard NOTIFY closeGuardChanged)
    // Windows shows a window before it has drawn anything, and then there's
    // only an empty frame. With this on, the window is cloaked from before it's
    // first shown until its first frame is out: it's there for Windows and gets
    // its size, place and focus, but can't be seen. Set it before the window
    // shows; it holds once. Where Windows won't cloak it, and on Linux and the
    // Mac, it does nothing. See startHold() for everything that ends it.
    Q_PROPERTY(bool holdUntilDrawn READ holdUntilDrawn WRITE setHoldUntilDrawn NOTIFY holdUntilDrawnChanged)
    // Off while the first picture isn't finished: the hold then goes on past the
    // first frame, to the first one drawn with this on, and no longer than
    // `holdLimit`.
    Q_PROPERTY(bool readyToShow READ readyToShow WRITE setReadyToShow NOTIFY readyToShowChanged)
    // How long a hold may last, in ms. Changed during one, it starts anew, once.
    Q_PROPERTY(int holdLimit READ holdLimit WRITE setHoldLimit NOTIFY holdLimitChanged)
    // Linux: the desktop draws the title bar and the frame, in place of the app's
    // own buttons, dragging and resizing. Nothing elsewhere.
    Q_PROPERTY(bool systemTitleBar READ systemTitleBar WRITE setSystemTitleBar NOTIFY systemTitleBarChanged)
    // The window is held that way now.
    Q_PROPERTY(bool held READ held NOTIFY heldChanged)

public:
    explicit NativeWindow(QWindow *parent = nullptr);
    ~NativeWindow() override;
    bool holdUntilDrawn() const { return m_holdUntilDrawn; }
    void setHoldUntilDrawn(bool on);
    bool readyToShow() const { return m_readyToShow.load(std::memory_order_relaxed); }
    void setReadyToShow(bool ready);
    int holdLimit() const { return m_holdLimit; }
    void setHoldLimit(int ms);
    bool held() const { return m_held; }
    bool systemTitleBar() const { return m_systemTitleBar; }
    void setSystemTitleBar(bool on);
    bool softwareRendering() const { return m_softwareRendering; }
    bool closeGuard() const { return m_closeGuard; }
    void setCloseGuard(bool on);

    bool backdrop() const { return m_backdrop; }
    void setBackdrop(bool on);
    bool acrylic() const { return m_acrylic; }
    void setAcrylic(bool on);
    bool micaAlt() const { return m_micaAlt; }
    void setMicaAlt(bool on);
    bool darkFrame() const { return m_darkFrame; }
    void setDarkFrame(bool dark);
    QColor surfaceColor() const { return m_surfaceColor; }
    void setSurfaceColor(const QColor &color);
    qreal captionHeight() const { return m_captionHeight; }
    void setCaptionHeight(qreal height);
    QQuickItem *maximizeButton() const { return m_maximizeButton; }
    void setMaximizeButton(QQuickItem *item);
    bool maximizeHovered() const { return m_maximizeHovered; }
    bool maximizePressed() const { return m_maximizePressed; }
    static bool systemBackdropSupported();
    static bool hideFromScreenCaptureSupported();

    // Interactive items inside the title strip (buttons, search fields):
    // clicks there go to the item instead of dragging the window.
    Q_INVOKABLE void addCaptionHole(QQuickItem *item);
    Q_INVOKABLE void removeCaptionHole(QQuickItem *item);

    Q_INVOKABLE void toggleMaximized();
    // Shows, restores and focuses the window, even when another app is in
    // front (the caller must have the right to take the foreground).
    Q_INVOKABLE void bringToFront();
    // Flashes the taskbar button until the window is activated.
    Q_INVOKABLE void flash();
    // Releases scene-graph/D3D resources, destroys the native HWND, and
    // schedules deletion when closing to the tray.
    Q_INVOKABLE void releaseAndTeardown();
    // Captures the rendered window contents to an image file on disk.
    Q_INVOKABLE bool grabToFile(const QString &path);

    bool isCaptionHoleAt(const QPointF &scenePoint) const;


signals:
    void backdropChanged();
    void acrylicChanged();
    void micaAltChanged();
    void darkFrameChanged();
    void surfaceColorChanged();
    void captionHeightChanged();
    void maximizeButtonChanged();
    void maximizeStateChanged();
    void windowVisibilityChanged();
    void closeRequested();
    void closeGuardChanged();
    void closeBlocked();
    void softwareRenderingChanged();
    void holdUntilDrawnChanged();
    void readyToShowChanged();
    void holdLimitChanged();
    void heldChanged();
    void systemTitleBarChanged();

protected:
    bool event(QEvent *event) override;
    bool nativeEvent(const QByteArray &eventType, void *message, qintptr *result) override;

private:
    void checkAdapter();
    bool m_softwareRendering = false;
    bool m_closeGuard = false;
    bool m_adapterChecked = false;
    void applyFrame();
#ifdef __linux__
    void followTitleBar();
    // Its size when it's neither maximized nor full screen.
    QSize m_normalSize;
#endif
    bool m_systemTitleBar = false;
#ifndef _WIN32
    QColor frameColor() const;
#endif
    long hitTest(int screenX, int screenY) const;
    bool itemContains(const QQuickItem *item, const QPointF &scenePoint) const;
    void setMaximizeState(bool hovered, bool pressed);

    bool m_backdrop = true;
    bool m_acrylic = false;
    bool m_micaAlt = false;
    bool m_darkFrame = false;
    QColor m_surfaceColor;
    // This window's QML engine is known (see event()).
    bool m_engineRegistered = false;
    qreal m_captionHeight = 48;
    QPointer<QQuickItem> m_maximizeButton;
    bool m_maximizeHovered = false;
    bool m_maximizePressed = false;
    std::vector<QPointer<QQuickItem>> m_holes;

    void startHold();
    void endHold(bool forced);
    void dropHold();
    void nextFrameStep(const char *name);
    void noteOpening();
    void noteShown();
    void framePresented(qint64 ms, bool ready);
    void reportOpening();

    bool m_holdUntilDrawn = false;
    // Read where frames are presented.
    std::atomic<bool> m_readyToShow { true };
    int m_holdLimit = 1000;
    bool m_holdExtended = false;
    bool m_held = false;
    // One hold for a window's life.
    bool m_holdUsed = false;
    std::shared_ptr<CloakGuard> m_guard;
    QTimer m_holdTimer;
    // The window in front as this one was asked for (an HWND).
    void *m_frontBefore = nullptr;
    // The next frame is one framePresented() waits for. Set here, read where
    // frames are presented.
    std::atomic<bool> m_awaitFrame { false };
    // What the first frame is at, while it's drawn: a name for open_steps.rs.
    const char *m_frameStep = nullptr;
    // How opening it went, in ms since it was asked for; below zero, not yet.
    struct Opening {
        qint64 built = -1;
        qint64 shown = -1;
        qint64 frame = -1;
        qint64 visible = -1;
        bool forced = false;
    };
    Opening m_opening;
    QTimer m_reportTimer;
};
