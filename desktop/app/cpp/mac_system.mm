// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// What the app asks macOS about the Mac itself: how it looks, its power, its
// keyboard layout and its network, and when any of those change. Changes go to
// the tray's action queue through nl_mac_tray_push_action, which works with the
// menu bar icon hidden too.

#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <IOKit/IOKitKeys.h>
#import <IOKit/IOKitLib.h>
#import <IOKit/ps/IOPSKeys.h>
#import <IOKit/ps/IOPowerSources.h>
#import <Network/Network.h>

#include <cstddef>
#include <cstdint>
#include <vector>

extern "C" {
void nl_mac_tray_push_action(const char *action);
// `count` UTF-16 units: what each key types (`KeyLayout::from_units`).
typedef void (*NLKeyLayoutChanged)(const uint16_t *units, size_t count);
typedef void (*NLNetworkChanged)(void);
}

namespace {

NLKeyLayoutChanged gLayoutChanged = nullptr;

// The keys of the main block, as `mac_input::LAYOUT_KEYS`.
constexpr UInt16 kLayoutKeys = 0x33;

// Adds what each key of `source` types alone, with Shift and with Command.
void addLayout(TISInputSourceRef source, std::vector<uint16_t> &units)
{
    if (!source)
        return;
    const auto data = static_cast<CFDataRef>(TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData));
    if (!data)
        return;
    const auto *layout = reinterpret_cast<const UCKeyboardLayout *>(CFDataGetBytePtr(data));
    const UInt32 states[] = { 0, (shiftKey >> 8) & 0xFF, (cmdKey >> 8) & 0xFF };
    for (const UInt32 modifiers : states) {
        for (UInt16 key = 0; key < kLayoutKeys; ++key) {
            UInt32 deadKeys = 0;
            UniChar typed[4] = {};
            UniCharCount length = 0;
            const OSStatus status = UCKeyTranslate(layout, key, kUCKeyActionDown, modifiers, LMGetKbdType(),
                kUCKeyTranslateNoDeadKeysMask, &deadKeys, 4, &length, typed);
            units.push_back(status == noErr && length == 1 ? typed[0] : 0);
        }
    }
}

// Main thread only, as the input source calls require.
void readLayout()
{
    if (!gLayoutChanged)
        return;
    std::vector<uint16_t> units;
    // The layout in use, then the Latin one macOS reads shortcuts by when the
    // first has no Latin letters.
    for (TISInputSourceRef source :
        { TISCopyCurrentKeyboardLayoutInputSource(), TISCopyCurrentASCIICapableKeyboardLayoutInputSource() }) {
        addLayout(source, units);
        if (source)
            CFRelease(source);
    }
    gLayoutChanged(units.data(), units.size());
}

} // namespace

@interface NLSystemObserver : NSObject
- (void)appearanceChanged:(NSNotification *)note;
- (void)layoutChanged:(NSNotification *)note;
- (void)woke:(NSNotification *)note;
@end

@implementation NLSystemObserver
- (void)appearanceChanged:(NSNotification *)note
{
    (void)note;
    nl_mac_tray_push_action("APPEARANCE");
}
- (void)layoutChanged:(NSNotification *)note
{
    (void)note;
    readLayout();
}
- (void)woke:(NSNotification *)note
{
    (void)note;
    nl_mac_tray_push_action("RESUMED");
}
@end

namespace {
NLSystemObserver *gObserver = nil;
nw_path_monitor_t gPathMonitor = nil;
} // namespace

extern "C" {

// Posts one of the media and volume keys (NX_KEYTYPE_*): system events, as the
// keyboard's own are, since they have no key code. Any thread.
void nl_mac_media_key(int32_t key, bool down, bool repeat)
{
    @autoreleasepool {
        const NSInteger state = down ? 0xA : 0xB;
        // 8 is NX_SUBTYPE_AUX_CONTROL_BUTTONS.
        NSEvent *event = [NSEvent otherEventWithType:NSEventTypeSystemDefined
                                            location:NSZeroPoint
                                       modifierFlags:static_cast<NSEventModifierFlags>(state << 8)
                                           timestamp:0
                                        windowNumber:0
                                             context:nil
                                             subtype:8
                                               data1:(static_cast<NSInteger>(key) << 16) | (state << 8) | (repeat ? 1 : 0)
                                               data2:-1];
        if (event.CGEvent)
            CGEventPost(kCGHIDEventTap, event.CGEvent);
    }
}

// How long a key is down before it repeats, and how often then, in units of 15 ms.
// -1 for one the user never set. Any thread.
void nl_mac_key_repeat(int64_t *delay, int64_t *every)
{
    @autoreleasepool {
        NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
        const auto read = [defaults](NSString *name) -> int64_t {
            id value = [defaults objectForKey:name];
            return [value isKindOfClass:NSNumber.class] ? [value longLongValue] : -1;
        };
        *delay = read(@"InitialKeyRepeat");
        *every = read(@"KeyRepeat");
    }
}

// Reads the keyboard layout and watches it, dark mode, Reduce motion, Low Power
// Mode and waking up, for as long as the app runs. Main thread, once.
void nl_mac_system_watch(NLKeyLayoutChanged layoutChanged)
{
    @autoreleasepool {
        if (gObserver)
            return;
        gLayoutChanged = layoutChanged;
        readLayout();
        gObserver = [NLSystemObserver new];
        // Delivered at once: by default these wait until the app is in front,
        // which a menu bar app rarely is.
        NSDistributedNotificationCenter *system = NSDistributedNotificationCenter.defaultCenter;
        [system addObserver:gObserver
                      selector:@selector(appearanceChanged:)
                          name:@"AppleInterfaceThemeChangedNotification"
                        object:nil
            suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
        [system addObserver:gObserver
                      selector:@selector(layoutChanged:)
                          name:(__bridge NSString *)kTISNotifySelectedKeyboardInputSourceChanged
                        object:nil
            suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
        NSNotificationCenter *workspace = NSWorkspace.sharedWorkspace.notificationCenter;
        [workspace addObserver:gObserver
                      selector:@selector(appearanceChanged:)
                          name:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification
                        object:nil];
        [workspace addObserver:gObserver
                      selector:@selector(woke:)
                          name:NSWorkspaceDidWakeNotification
                        object:nil];
        if (@available(macOS 12.0, *)) {
            [NSNotificationCenter.defaultCenter addObserver:gObserver
                                                   selector:@selector(appearanceChanged:)
                                                       name:NSProcessInfoPowerStateDidChangeNotification
                                                     object:nil];
        }
    }
}

// Calls `changed` (any thread) when the Mac's network changes, until
// nl_mac_net_stop. One watch at a time.
void nl_mac_net_watch(NLNetworkChanged changed)
{
    if (gPathMonitor || !changed)
        return;
    gPathMonitor = nw_path_monitor_create();
    if (!gPathMonitor)
        return;
    nw_path_monitor_set_queue(gPathMonitor, dispatch_queue_create("app.nectarlink.network", DISPATCH_QUEUE_SERIAL));
    // The first report is how the network is now, not a change.
    __block bool first = true;
    nw_path_monitor_set_update_handler(gPathMonitor, ^(nw_path_t path) {
        (void)path;
        if (first)
            first = false;
        else
            changed();
    });
    nw_path_monitor_start(gPathMonitor);
}

void nl_mac_net_stop(void)
{
    if (gPathMonitor)
        nw_path_monitor_cancel(gPathMonitor);
    gPathMonitor = nil;
}

// The global setting, not NSApp's appearance: any thread may ask, and the
// app's own theme doesn't change the answer.
bool nl_mac_dark(void)
{
    @autoreleasepool {
        return [[NSUserDefaults.standardUserDefaults stringForKey:@"AppleInterfaceStyle"] isEqualToString:@"Dark"];
    }
}

bool nl_mac_reduce_motion(void)
{
    @autoreleasepool {
        return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
    }
}

bool nl_mac_low_power(void)
{
    @autoreleasepool {
        if (@available(macOS 12.0, *))
            return NSProcessInfo.processInfo.lowPowerModeEnabled;
        return false;
    }
}

void nl_mac_os_version(int64_t *major, int64_t *minor, int64_t *patch)
{
    @autoreleasepool {
        const NSOperatingSystemVersion version = NSProcessInfo.processInfo.operatingSystemVersion;
        *major = version.majorVersion;
        *minor = version.minorVersion;
        *patch = version.patchVersion;
    }
}

// The Mac's serial number as UTF-8 in `out`; false when it has none or it
// doesn't fit.
bool nl_mac_serial_number(char *out, size_t size)
{
    @autoreleasepool {
        const io_service_t platform
            = IOServiceGetMatchingService(MACH_PORT_NULL, IOServiceMatching("IOPlatformExpertDevice"));
        if (!platform)
            return false;
        id serial = CFBridgingRelease(
            IORegistryEntryCreateCFProperty(platform, CFSTR(kIOPlatformSerialNumberKey), kCFAllocatorDefault, 0));
        IOObjectRelease(platform);
        return [serial isKindOfClass:NSString.class] && [serial getCString:out
                                                                 maxLength:size
                                                                  encoding:NSUTF8StringEncoding];
    }
}

// Keeps App Nap from slowing the app's threads and timers down while it's in
// the background, or no longer. The Mac still sleeps when it's left alone. Any
// thread, any number of times.
void nl_mac_no_nap(bool on)
{
    @autoreleasepool {
        static id<NSObject> activity = nil;
        @synchronized(NSProcessInfo.class) {
            if (on && !activity) {
                activity = [NSProcessInfo.processInfo
                    beginActivityWithOptions:NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical
                                      reason:@"The mouse is on another device"];
            } else if (!on && activity) {
                [NSProcessInfo.processInfo endActivity:activity];
                activity = nil;
            }
        }
    }
}

// Whether the Mac runs on its battery now, and whether it has one built in.
void nl_mac_power(bool *onBattery, bool *hasBattery)
{
    *onBattery = false;
    *hasBattery = false;
    @autoreleasepool {
        id info = CFBridgingRelease(IOPSCopyPowerSourcesInfo());
        if (!info)
            return;
        CFTypeRef blob = (__bridge CFTypeRef)info;
        NSString *providing = (__bridge NSString *)IOPSGetProvidingPowerSourceType(blob);
        *onBattery = [providing isEqualToString:@kIOPSBatteryPowerValue];
        NSArray *sources = CFBridgingRelease(IOPSCopyPowerSourcesList(blob));
        for (id source in sources) {
            NSDictionary *about
                = (__bridge NSDictionary *)IOPSGetPowerSourceDescription(blob, (__bridge CFTypeRef)source);
            if ([about[@kIOPSTypeKey] isEqual:@kIOPSInternalBatteryType])
                *hasBattery = true;
        }
    }
}

} // extern "C"
