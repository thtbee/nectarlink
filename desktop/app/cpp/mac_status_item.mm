// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// NectarLink's menu bar item on macOS: a native NSStatusItem in place of Qt's
// QSystemTrayIcon, so it can show what's live (Nectar Island in the menu bar,
// as macOS shows Live Activities): a call's time, a transfer's percentage, a
// small badge for media. Its menu is the Qt one (app_helpers.cpp), opened on
// a right-click or Control-click, and on a left-click while nothing is live;
// a left-click while something is live opens the Island's card under the item
// instead. Clicks go to the tray's action queue through
// nl_mac_tray_push_action.
//
// Everything AppKit happens on the main thread. Setters may be called from any
// thread and hop there; where the item is and whether it can be seen are kept
// up to date on the main thread and read from any.
//
// Public API only: no private status bar calls, nothing that needs
// Accessibility or Screen Recording.

#import <AppKit/AppKit.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <iterator>
#include <mutex>

extern "C" void nl_mac_tray_push_action(const char *action);

// The glyphs Rust names (menu_bar_island::Glyph).
enum : int32_t {
    GlyphApp = 0,
    GlyphCall = 1,
    GlyphTransfer = 2,
    GlyphDone = 3,
    GlyphFailed = 4,
    GlyphMedia = 5,
};

@interface NLStatusItemTarget : NSObject
- (void)clicked:(id)sender;
- (void)windowChanged:(NSNotification *)note;
- (void)screensChanged:(NSNotification *)note;
@end

namespace {

NSStatusItem *gItem = nil;
NSMenu *gMenu = nil;
NLStatusItemTarget *gTarget = nil;
// The idle icon: NectarLink's, in colour or as a template glyph.
NSImage *gIcon = nil;
NSString *gTooltip = @"NectarLink";
// What's live (Rust's menu_bar_island::Look) and its tooltip.
int32_t gGlyph = GlyphApp;
NSString *gFull = @"";
NSString *gShort = @"";
NSString *gLiveTooltip = @"";
CGFloat gCap = 110;
// What's waiting, beside the idle icon and on the Dock icon: "3", "99+", or
// nothing.
NSString *gBadge = @"";
// The global click watch while the card is open.
id gClickMonitor = nil;

std::atomic<bool> gInSight { false };
std::mutex gAnchorMutex;
// Item, screen, and the screen below the menu bar, each x, y, width, height
// in points from the top left of the main screen (as Qt places windows).
double gAnchor[12] = {};
bool gHaveAnchor = false;

void onMain(dispatch_block_t block)
{
    if (NSThread.isMainThread)
        block();
    else
        dispatch_async(dispatch_get_main_queue(), block);
}

NSString *text(const char *utf8)
{
    NSString *s = utf8 ? [NSString stringWithUTF8String:utf8] : nil;
    return s ? s : @"";
}

NSImage *glyphImage(int32_t glyph)
{
    NSString *name = nil;
    switch (glyph) {
    case GlyphCall:
        name = @"phone.fill";
        break;
    case GlyphTransfer:
        name = @"arrow.up.arrow.down";
        break;
    case GlyphDone:
        name = @"checkmark.circle";
        break;
    case GlyphFailed:
        name = @"exclamationmark.circle";
        break;
    case GlyphMedia:
        name = @"music.note";
        break;
    default:
        return nil;
    }
    if (@available(macOS 11.0, *)) {
        NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
        [image setTemplate:YES];
        return image;
    }
    return nil;
}

// Where the item is and whether it can be seen. Main thread.
void refreshPlace()
{
    NSWindow *window = gItem.button.window;
    NSScreen *screen = window.screen;
    NSScreen *primary = NSScreen.screens.firstObject;
    if (!gItem || !window || !screen || !primary) {
        gInSight.store(false, std::memory_order_release);
        std::lock_guard<std::mutex> lock(gAnchorMutex);
        gHaveAnchor = false;
        return;
    }
    const NSRect item = window.frame;
    const NSRect whole = screen.frame;
    // Hidden by the user, behind a full-screen app or a menu bar set to hide,
    // or squeezed out by other items: not drawn on screen.
    bool inSight = gItem.isVisible && (window.occlusionState & NSWindowOcclusionStateVisible) != 0;
    if (@available(macOS 12.0, *)) {
        // On a screen with a camera housing, an item that doesn't fit sits
        // behind it, left of the area to its right. Empty without one.
        const NSRect right = screen.auxiliaryTopRightArea;
        if (!NSIsEmptyRect(right) && NSMinX(item) < NSMaxX(whole) - NSWidth(right))
            inSight = false;
    }
    gInSight.store(inSight, std::memory_order_release);

    // AppKit counts up from the main screen's bottom; Qt down from its top.
    const CGFloat flip = NSMaxY(primary.frame);
    const CGFloat itemTop = flip - NSMaxY(item);
    const CGFloat screenTop = flip - NSMaxY(whole);
    const CGFloat menuBottom = std::max(itemTop + NSHeight(item), screenTop + NSStatusBar.systemStatusBar.thickness);
    std::lock_guard<std::mutex> lock(gAnchorMutex);
    const double values[12] = {
        NSMinX(item), itemTop, NSWidth(item), NSHeight(item),
        NSMinX(whole), screenTop, NSWidth(whole), NSHeight(whole),
        NSMinX(whole), menuBottom, NSWidth(whole), screenTop + NSHeight(whole) - menuBottom,
    };
    std::copy(std::begin(values), std::end(values), std::begin(gAnchor));
    gHaveAnchor = NSWidth(item) > 0 && NSWidth(whole) > 0;
}

// Once AppKit has laid out what just changed.
void refreshPlaceSoon()
{
    dispatch_async(dispatch_get_main_queue(), ^{
        refreshPlace();
    });
}

// Puts the idle icon or what's live on the item. Main thread.
void applyLook()
{
    NSStatusBarButton *button = gItem.button;
    if (!button)
        return;
    NSImage *glyph = gGlyph == GlyphApp ? nil : glyphImage(gGlyph);
    NSImage *image = glyph ? glyph : gIcon;
    // Digits keep their width, so a call's time doesn't make the item jitter.
    button.font = [NSFont monospacedDigitSystemFontOfSize:[NSFont menuBarFontOfSize:0].pointSize
                                                   weight:NSFontWeightRegular];
    button.lineBreakMode = NSLineBreakByTruncatingTail;
    button.image = image;
    gItem.length = NSVariableStatusItemLength;

    NSString *title = gGlyph == GlyphApp ? gBadge : gFull;
    button.title = title;
    button.imagePosition = title.length > 0 ? NSImageLeading : NSImageOnly;
    if (title.length > 0 && button.intrinsicContentSize.width > gCap) {
        // The name doesn't fit: the shorter text, cut at the cap if need be.
        title = gShort;
        button.title = title;
        button.imagePosition = title.length > 0 ? NSImageLeading : NSImageOnly;
        if (title.length > 0 && button.intrinsicContentSize.width > gCap)
            gItem.length = gCap;
    }
    NSString *tip = gGlyph != GlyphApp && gLiveTooltip.length > 0 ? gLiveTooltip : gTooltip;
    button.toolTip = tip;
    [button setAccessibilityLabel:tip];
    refreshPlaceSoon();
}

void showMenu()
{
    if (!gItem || !gMenu)
        return;
    // The menu opens from the item, highlighted, as a status item's does, and
    // the call returns once it has closed.
    gItem.menu = gMenu;
    [gItem.button performClick:nil];
    gItem.menu = nil;
}

void stopClickWatch()
{
    if (gClickMonitor) {
        [NSEvent removeMonitor:gClickMonitor];
        gClickMonitor = nil;
    }
}

} // namespace

@implementation NLStatusItemTarget

- (void)clicked:(id)sender
{
    (void)sender;
    NSEvent *event = NSApp.currentEvent;
    const bool secondary = event.type == NSEventTypeRightMouseUp || event.type == NSEventTypeRightMouseDown
        || (event.modifierFlags & NSEventModifierFlagControl) != 0;
    if (!secondary && gGlyph != GlyphApp) {
        nl_mac_tray_push_action("ISLAND_PANEL");
        return;
    }
    showMenu();
}

- (void)windowChanged:(NSNotification *)note
{
    if (gItem && note.object == gItem.button.window)
        refreshPlace();
}

- (void)screensChanged:(NSNotification *)note
{
    (void)note;
    refreshPlaceSoon();
}

@end

extern "C" {

// Makes the menu bar item with `menu` (a Qt menu's NSMenu) as its menu.
// Main thread. False when it can't, and Qt's tray icon is used instead.
bool nl_mac_status_item_create(void *menu)
{
    if (!NSThread.isMainThread || !menu)
        return false;
    @autoreleasepool {
        if (!gItem) {
            NSStatusItem *item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
            if (!item || !item.button) {
                if (item)
                    [NSStatusBar.systemStatusBar removeStatusItem:item];
                return false;
            }
            gItem = item;
            // Keeps the place the user dragged it to.
            gItem.autosaveName = @"NectarLink";
            gTarget = [NLStatusItemTarget new];
            NSStatusBarButton *button = gItem.button;
            button.target = gTarget;
            button.action = @selector(clicked:);
            [button sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp];
            NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
            for (NSNotificationName name in @[ NSWindowDidChangeOcclusionStateNotification,
                     NSWindowDidMoveNotification, NSWindowDidResizeNotification ])
                [center addObserver:gTarget selector:@selector(windowChanged:) name:name object:nil];
            [center addObserver:gTarget
                       selector:@selector(screensChanged:)
                           name:NSApplicationDidChangeScreenParametersNotification
                         object:nil];
            [NSWorkspace.sharedWorkspace.notificationCenter addObserver:gTarget
                                                               selector:@selector(screensChanged:)
                                                                   name:NSWorkspaceActiveSpaceDidChangeNotification
                                                                 object:nil];
        }
        gMenu = (__bridge NSMenu *)menu;
        applyLook();
        return true;
    }
}

// Removes the item. Main thread, before its menu goes.
void nl_mac_status_item_destroy(void)
{
    if (!NSThread.isMainThread)
        return;
    @autoreleasepool {
        stopClickWatch();
        if (gTarget) {
            [NSNotificationCenter.defaultCenter removeObserver:gTarget];
            [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:gTarget];
        }
        if (gItem)
            [NSStatusBar.systemStatusBar removeStatusItem:gItem];
        gItem = nil;
        gMenu = nil;
        gTarget = nil;
        gInSight.store(false, std::memory_order_release);
        std::lock_guard<std::mutex> lock(gAnchorMutex);
        gHaveAnchor = false;
    }
}

// The idle icon: the PNG at `path`, drawn by the menu bar in its own colour
// when `is_template` (a black glyph), as it is otherwise.
void nl_mac_status_item_set_icon(const char *path, bool is_template)
{
    @autoreleasepool {
        NSString *file = text(path);
        onMain(^{
            NSImage *image = file.length > 0 ? [[NSImage alloc] initWithContentsOfFile:file] : nil;
            if (!image)
                return;
            // A menu bar icon is 18 points; the file has the pixels for it.
            image.size = NSMakeSize(18, 18);
            [image setTemplate:is_template];
            gIcon = image;
            if (gItem)
                applyLook();
        });
    }
}

void nl_mac_status_item_set_tooltip(const char *tooltip)
{
    @autoreleasepool {
        NSString *tip = text(tooltip);
        onMain(^{
            gTooltip = tip;
            if (gItem)
                applyLook();
        });
    }
}

// What's live: `glyph` (menu_bar_island::Glyph), the text with the caller's
// name and the text for when that's wider than `cap` points, and the tooltip.
// GlyphApp puts the idle icon back.
void nl_mac_status_item_set_live(
    int32_t glyph, const char *full, const char *short_text, const char *tooltip, double cap)
{
    @autoreleasepool {
        NSString *fullText = text(full);
        NSString *shortText = text(short_text);
        NSString *tip = text(tooltip);
        onMain(^{
            const bool same = glyph == gGlyph && [fullText isEqualToString:gFull]
                && [shortText isEqualToString:gShort] && [tip isEqualToString:gLiveTooltip] && cap == gCap;
            if (same)
                return;
            gGlyph = glyph;
            gFull = fullText;
            gShort = shortText;
            gLiveTooltip = tip;
            gCap = cap > 0 ? cap : 110;
            if (gItem)
                applyLook();
        });
    }
}

// What's waiting on the phones: `label` is the count's text, empty for none.
// It's on the Dock icon, and beside the menu bar icon while nothing is live.
void nl_mac_set_badge(const char *label)
{
    @autoreleasepool {
        NSString *badge = text(label);
        // Always queued, even on the main thread: updates come from any thread
        // in the order app_badge.rs gives them, and one run inline would
        // overtake one still queued, leaving the older count on the icons.
        dispatch_async(dispatch_get_main_queue(), ^{
            gBadge = badge;
            NSApp.dockTile.badgeLabel = badge.length > 0 ? badge : nil;
            if (gItem)
                applyLook();
        });
    }
}

// Where the item is, its screen, and that screen below the menu bar, each as
// x, y, width, height in points from the top left of the main screen, into
// `out` (12 values). False while it isn't known.
bool nl_mac_status_item_anchor(double *out)
{
    if (!out)
        return false;
    std::lock_guard<std::mutex> lock(gAnchorMutex);
    if (!gHaveAnchor)
        return false;
    std::copy(std::begin(gAnchor), std::end(gAnchor), out);
    return true;
}

// Whether the item can be seen: shown, the menu bar on screen, and not
// behind the camera housing.
bool nl_mac_status_item_in_sight(void)
{
    return gInSight.load(std::memory_order_acquire);
}

// The Island's card is open under the item, or closed: the item stays
// highlighted while it's open, and a click anywhere outside NectarLink
// closes it (a mouse click, which needs no permission to watch).
void nl_mac_status_item_set_panel_open(bool open)
{
    @autoreleasepool {
        onMain(^{
            if (gItem)
                gItem.button.highlighted = open;
            if (open && !gClickMonitor) {
                gClickMonitor = [NSEvent
                    addGlobalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown
                        | NSEventMaskOtherMouseDown
                                                  handler:^(NSEvent *event) {
                                                      (void)event;
                                                      nl_mac_tray_push_action("PANEL_DISMISS");
                                                  }];
            } else if (!open) {
                stopClickWatch();
            }
        });
    }
}

} // extern "C"
