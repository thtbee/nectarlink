// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// What the floating windows (Nectar Island, the Shelf) need from AppKit: where
// the primary screen's usable area is, and the window behavior Qt doesn't give.

#import <AppKit/AppKit.h>

#include <algorithm>
#include <cmath>
#include <cstdint>

extern "C" {

// The primary screen's work area, the screen minus the menu bar and the Dock,
// in physical pixels from the top left, as the other systems report it
// (QML divides by the device pixel ratio). False without a screen.
//
// Its top is never above the menu bar's bottom, the camera housing's or the
// status bar's height: with the menu bar set to hide, the visible frame
// reaches the top of the screen, and a window placed there would sit under
// the notch, and under the menu bar as it slides in.
bool nl_mac_work_area(int32_t *x, int32_t *y, int32_t *width, int32_t *height)
{
    @autoreleasepool {
        // The first screen is the one with the menu bar.
        NSScreen *primary = NSScreen.screens.firstObject;
        if (!primary)
            return false;
        const NSRect frame = primary.frame;
        const NSRect usable = primary.visibleFrame;
        const CGFloat scale = primary.backingScaleFactor;
        CGFloat top = NSMaxY(frame) - NSMaxY(usable);
        if (@available(macOS 12.0, *))
            top = std::max(top, primary.safeAreaInsets.top);
        top = std::max(top, NSStatusBar.systemStatusBar.thickness);
        const CGFloat bottom = NSMinY(usable) - NSMinY(frame);
        const CGFloat usableHeight = NSHeight(frame) - top - bottom;
        // AppKit counts from the bottom left; Qt, and the callers, from the top left.
        *x = static_cast<int32_t>(std::lround((usable.origin.x - frame.origin.x) * scale));
        *y = static_cast<int32_t>(std::lround(top * scale));
        *width = static_cast<int32_t>(std::lround(usable.size.width * scale));
        *height = static_cast<int32_t>(std::lround(usableHeight * scale));
        return *width > 0 && *height > 0;
    }
}

// Makes this app's window titled `title` behave as an overlay: above other
// windows, on every Space, and still there when the app isn't the active one
// (a Qt tool window hides then, which a menu bar app always is). Qt sets
// these when it makes the window, so this runs once it's on screen. Not over
// full-screen apps, as on Windows, where the Island steps aside for them.
//
// Floating level, above app windows but below the menu bar, the Dock and
// macOS's own panels: the window can never cover the menu bar, even while
// it slides in, or a menu bar item's menu.
void nl_mac_style_overlay_window(const char *title, bool non_activating)
{
    @autoreleasepool {
        NSString *wanted = [NSString stringWithUTF8String:title ? title : ""];
        for (NSWindow *window in NSApp.windows) {
            if (![window.title isEqualToString:wanted])
                continue;
            window.level = NSFloatingWindowLevel;
            window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces
                | NSWindowCollectionBehaviorStationary | NSWindowCollectionBehaviorIgnoresCycle;
            window.hidesOnDeactivate = NO;
            window.canHide = NO;
            // The pill draws its own shadow.
            window.hasShadow = NO;
            window.acceptsMouseMovedEvents = YES;
            if ([window isKindOfClass:NSPanel.class]) {
                NSPanel *panel = static_cast<NSPanel *>(window);
                panel.floatingPanel = YES;
                panel.becomesKeyOnlyIfNeeded = non_activating;
                if (non_activating)
                    panel.styleMask |= NSWindowStyleMaskNonactivatingPanel;
            }
        }
    }
}

// Turns off the animation AppKit gives the window (`view` is its Qt view) as it
// opens and closes, or gives back the one it had. Used by window_motion.cpp.
void nl_mac_still_window(void *view, bool still)
{
    @autoreleasepool {
        NSWindow *window = ((__bridge NSView *)view).window;
        if (!window)
            return;
        static NSMapTable<NSWindow *, NSNumber *> *before = [NSMapTable weakToStrongObjectsMapTable];
        NSNumber *had = [before objectForKey:window];
        if (still) {
            if (!had)
                [before setObject:@(window.animationBehavior) forKey:window];
            window.animationBehavior = NSWindowAnimationBehaviorNone;
        } else if (had) {
            window.animationBehavior = static_cast<NSWindowAnimationBehavior>(had.integerValue);
            [before removeObjectForKey:window];
        }
    }
}

// Lets clicks through the window (`view` is its Qt view) to the ones under
// it, or takes them again. Used by InputRegion (input_region.cpp).
void nl_mac_set_ignores_mouse_events(void *view, bool ignore)
{
    @autoreleasepool {
        NSWindow *window = ((__bridge NSView *)view).window;
        if (window && window.ignoresMouseEvents != ignore)
            window.ignoresMouseEvents = ignore;
    }
}

// Calls `moved(context)` on the main thread each time the pointer moves, over
// this app's windows and others', until nl_mac_unwatch_pointer with what this
// returns. Watching the mouse needs no permission.
void *nl_mac_watch_pointer(void (*moved)(void *context), void *context)
{
    @autoreleasepool {
        const NSEventMask mask = NSEventMaskMouseMoved | NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp;
        NSMutableArray *monitors = [NSMutableArray array];
        id elsewhere = [NSEvent addGlobalMonitorForEventsMatchingMask:mask
                                                              handler:^(NSEvent *event) {
                                                                  (void)event;
                                                                  moved(context);
                                                              }];
        if (elsewhere)
            [monitors addObject:elsewhere];
        id here = [NSEvent addLocalMonitorForEventsMatchingMask:mask
                                                        handler:^NSEvent *(NSEvent *event) {
                                                            moved(context);
                                                            return event;
                                                        }];
        if (here)
            [monitors addObject:here];
        return const_cast<void *>(CFBridgingRetain(monitors));
    }
}

void nl_mac_unwatch_pointer(void *watch)
{
    if (!watch)
        return;
    @autoreleasepool {
        NSArray *monitors = CFBridgingRelease(watch);
        for (id monitor in monitors)
            [NSEvent removeMonitor:monitor];
    }
}

// Frontmost external application's PID, or 0 if NectarLink itself is frontmost.
int32_t nl_mac_frontmost_external_pid()
{
    @autoreleasepool {
        NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (!app || app.processIdentifier == NSProcessInfo.processInfo.processIdentifier)
            return 0;
        return static_cast<int32_t>(app.processIdentifier);
    }
}

// Whether an external application with `pid` is still running.
bool nl_mac_pid_alive(int32_t pid)
{
    if (pid <= 0)
        return false;
    @autoreleasepool {
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        return app != nil && !app.terminated;
    }
}

// Activates the external application with `pid` so a synthetic Cmd+V lands in it.
bool nl_mac_activate_pid(int32_t pid)
{
    if (pid <= 0)
        return false;
    @autoreleasepool {
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!app || app.terminated)
            return false;
        if (@available(macOS 14.0, *))
            return [app activateWithOptions:0];
        else
            return [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
    }
}

} // extern "C"
