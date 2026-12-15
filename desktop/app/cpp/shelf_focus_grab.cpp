// SPDX-License-Identifier: GPL-3.0-or-later
#include "shelf_focus_grab.h"

#include "hyprland-focus-grab-v1-client-protocol.h"
#include <QtCore/QTimer>
#include <QtCore/QVariant>
#include <QtGui/QGuiApplication>
#include <QtGui/QPlatformSurfaceEvent>
#include <QtGui/QWindow>
#include <qpa/qplatformnativeinterface.h>
#include <cstring>

namespace {
class ShelfFocusGrab final : public QObject {
public:
    ShelfFocusGrab(QWindow *window, wl_display *display)
        : QObject(window), window_(window), registry_(wl_display_get_registry(display))
    {
        if (!registry_)
            return;
        static const wl_registry_listener listener{globalAdded, globalRemoved};
        wl_registry_add_listener(registry_, &listener, this);
        window_->installEventFilter(this);
    }

    ~ShelfFocusGrab() override
    {
        release();
        if (manager_)
            hyprland_focus_grab_manager_v1_destroy(manager_);
        if (registry_)
            wl_registry_destroy(registry_);
    }

    void sync()
    {
        if (!wantsGrab() || !window_->isExposed()) {
            release();
            return;
        }
        if (!manager_ || grab_ || dismissPending_)
            return;
        auto *native = QGuiApplication::platformNativeInterface();
        auto *surface = native ? static_cast<wl_surface *>(native->nativeResourceForWindow("surface", window_)) : nullptr;
        if (!surface)
            return;
        grab_ = hyprland_focus_grab_manager_v1_create_grab(manager_);
        if (!grab_)
            return;
        static const hyprland_focus_grab_v1_listener listener{cleared};
        hyprland_focus_grab_v1_add_listener(grab_, &listener, this);
        hyprland_focus_grab_v1_add_surface(grab_, surface);
        hyprland_focus_grab_v1_commit(grab_);
    }

protected:
    bool eventFilter(QObject *watched, QEvent *event) override
    {
        if (event->type() == QEvent::Expose)
            sync();
        else if (event->type() == QEvent::Hide
            || (event->type() == QEvent::PlatformSurface
                && static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType() == QPlatformSurfaceEvent::SurfaceAboutToBeDestroyed))
            release();
        return QObject::eventFilter(watched, event);
    }

private:
    bool wantsGrab() const
    {
        return window_->isVisible() && !window_->property("keepOpen").toBool()
            && !window_->property("nativeDragActive").toBool() && !window_->property("closing").toBool()
            && !window_->property("autoClosePending").toBool();
    }

    void release()
    {
        if (grab_) {
            hyprland_focus_grab_v1_destroy(grab_);
            grab_ = nullptr;
        }
    }

    static void globalAdded(void *data, wl_registry *registry, uint32_t name, const char *interface, uint32_t)
    {
        auto *self = static_cast<ShelfFocusGrab *>(data);
        if (self->manager_ || std::strcmp(interface, hyprland_focus_grab_manager_v1_interface.name) != 0)
            return;
        self->manager_ = static_cast<hyprland_focus_grab_manager_v1 *>(
            wl_registry_bind(registry, name, &hyprland_focus_grab_manager_v1_interface, 1));
        if (!self->manager_)
            return;
        self->managerName_ = name;
        self->window_->setProperty("nativeFocusGrabSupported", true);
        self->sync();
    }

    static void globalRemoved(void *data, wl_registry *, uint32_t name)
    {
        auto *self = static_cast<ShelfFocusGrab *>(data);
        if (!self->manager_ || name != self->managerName_)
            return;
        self->release();
        hyprland_focus_grab_manager_v1_destroy(self->manager_);
        self->manager_ = nullptr;
        self->window_->setProperty("nativeFocusGrabSupported", false);
    }

    static void cleared(void *data, hyprland_focus_grab_v1 *grab)
    {
        auto *self = static_cast<ShelfFocusGrab *>(data);
        if (grab != self->grab_)
            return;
        self->release();
        self->dismissPending_ = true;
        QTimer::singleShot(0, self, [self] {
            self->dismissPending_ = false;
            if (self->wantsGrab())
                QMetaObject::invokeMethod(self->window_, "closeOnFocusLoss");
        });
    }

    QWindow *window_;
    wl_registry *registry_;
    hyprland_focus_grab_manager_v1 *manager_ = nullptr;
    hyprland_focus_grab_v1 *grab_ = nullptr;
    uint32_t managerName_ = 0;
    bool dismissPending_ = false;
};
}

void syncShelfFocusGrab(QWindow *window)
{
    auto *grab = static_cast<ShelfFocusGrab *>(window->property("_nl_shelf_focus_grab").value<QObject *>());
    if (!grab) {
        auto *wayland = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
        if (!wayland || !wayland->display())
            return;
        grab = new ShelfFocusGrab(window, wayland->display());
        window->setProperty("_nl_shelf_focus_grab", QVariant::fromValue(static_cast<QObject *>(grab)));
    }
    grab->sync();
}
