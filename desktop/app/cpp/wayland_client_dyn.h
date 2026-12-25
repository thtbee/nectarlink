// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#pragma once

// libwayland-client's functions, found when they're first needed instead of
// linked, so the app starts on an X11 system without it. On Wayland, Qt's own
// plugin has it loaded. Include this before anything that includes
// wayland-client.h: the inline functions there then call through these.

#include <wayland-client-core.h>

extern "C" {
extern decltype(&wl_proxy_marshal_flags) nl_wl_proxy_marshal_flags;
extern decltype(&wl_proxy_get_version) nl_wl_proxy_get_version;
extern decltype(&wl_proxy_add_listener) nl_wl_proxy_add_listener;
extern decltype(&wl_proxy_destroy) nl_wl_proxy_destroy;
extern const struct wl_interface *nl_wl_registry_interface;
// Stands in for wl_surface's own in the focus-grab protocol's tables
// (build.rs), which have to be there before the library is. For a request
// that passes a surface libwayland doesn't read it.
extern const struct wl_interface nl_wl_surface_interface;
}

#define wl_proxy_marshal_flags (*nl_wl_proxy_marshal_flags)
#define wl_proxy_get_version (*nl_wl_proxy_get_version)
#define wl_proxy_add_listener (*nl_wl_proxy_add_listener)
#define wl_proxy_destroy (*nl_wl_proxy_destroy)
#define wl_registry_interface (*nl_wl_registry_interface)
