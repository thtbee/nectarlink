// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// Mac notifications through UNUserNotificationCenter (mac/toast.rs): buttons
// (Answer and Decline on a call), a reply field, an update in place for
// progress, removal by identifier, and Focus applied by macOS.
//
// UNUserNotificationCenter needs an app bundle: without one (the program run
// from a terminal, the tests) asking for the centre throws, so nothing here
// touches it unless nl_mac_notify_start found one, and mac/toast.rs shows
// notifications another way.
//
// Its calls are safe from any thread, and its answers come on its own
// queues; the callbacks into Rust may run on any thread.

#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>

#include <atomic>
#include <cstdint>
#include <cstring>

extern "C" {
// What the user did: kind 0 opened, 1 a button, 2 sent a reply, 3 cleared it.
typedef void (*NlNotifyEvent)(
    int32_t kind, const char *device, const char *key, const char *action, const char *text);
// What macOS allows, when that changes (the numbers of nl_mac_notify_status).
typedef void (*NlNotifyStatus)(int32_t status);
}

// What macOS allows NectarLink: not read yet, not asked yet, allowed, turned
// off by the user, or not to be had (no app bundle, or asking failed).
enum : int32_t {
    StatusChecking = -1,
    StatusNotAsked = 0,
    StatusAllowed = 1,
    StatusDenied = 2,
    StatusUnavailable = 3,
};

@interface NLNotifyDelegate : NSObject <UNUserNotificationCenterDelegate>
@end

namespace {

std::atomic<int32_t> gStatus { StatusUnavailable };
std::atomic<bool> gAsked { false };
NlNotifyEvent gOnEvent = nullptr;
NlNotifyStatus gOnStatus = nullptr;
// The centre keeps its delegate weakly.
NLNotifyDelegate *gDelegate = nil;

// Categories registered so far, by identifier, oldest first. macOS takes the
// whole set each time; a notification's buttons come from its category.
NSMutableDictionary<NSString *, UNNotificationCategory *> *gCategories = nil;
NSMutableArray<NSString *> *gCategoryOrder = nil;
NSObject *gCategoryLock = nil;
// More than enough for the button sets phone apps use at once.
constexpr NSUInteger MaxCategories = 64;

// Posts not yet handed to macOS (one waits while its category is registered),
// by identifier: each post's number, and its device. A removal, or a newer
// post with the same identifier, drops the entry, so a post that was waiting
// is never shown after the phone cleared it. Guarded by gCategoryLock.
NSMutableDictionary<NSString *, NSNumber *> *gPendingPost = nil;
NSMutableDictionary<NSString *, NSString *> *gPendingDevice = nil;
uint64_t gPostCount = 0;

UNUserNotificationCenter *center()
{
    return UNUserNotificationCenter.currentNotificationCenter;
}

NSString *text(const char *utf8)
{
    NSString *s = utf8 ? [NSString stringWithUTF8String:utf8] : nil;
    return s ? s : @"";
}

void setStatus(int32_t status)
{
    const int32_t old = gStatus.exchange(status, std::memory_order_acq_rel);
    if (old != status && gOnStatus)
        gOnStatus(status);
}

int32_t statusOf(UNAuthorizationStatus status)
{
    switch (status) {
    case UNAuthorizationStatusNotDetermined:
        return StatusNotAsked;
    case UNAuthorizationStatusDenied:
        return StatusDenied;
    case UNAuthorizationStatusAuthorized:
    case UNAuthorizationStatusProvisional:
        return StatusAllowed;
    default:
        // A kind of permission added later: it still lets notifications in.
        return StatusAllowed;
    }
}

// Reads what macOS allows now. `failed` says asking just went wrong: if that
// left it unanswered, it can't be had.
void readStatus(bool failed)
{
    [center() getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        int32_t status = statusOf(settings.authorizationStatus);
        if (failed && status == StatusNotAsked)
            status = StatusUnavailable;
        setStatus(status);
    }];
}

NSString *string(NSDictionary *json, NSString *name)
{
    id value = json[name];
    return [value isKindOfClass:NSString.class] ? value : @"";
}

bool flag(NSDictionary *json, NSString *name)
{
    id value = json[name];
    return [value isKindOfClass:NSNumber.class] && [value boolValue];
}

// The category for a notification's buttons and reply field, from the
// request (see toast.rs request_json), made on first use.
UNNotificationCategory *makeCategory(NSString *identifier, NSDictionary *json)
{
    NSMutableArray<UNNotificationAction *> *actions = [NSMutableArray array];
    NSDictionary *reply = [json[@"reply"] isKindOfClass:NSDictionary.class] ? json[@"reply"] : nil;
    if (reply) {
        [actions addObject:[UNTextInputNotificationAction actionWithIdentifier:string(reply, @"id")
                                                                         title:string(reply, @"title")
                                                                       options:UNNotificationActionOptionAuthenticationRequired
                                                          textInputButtonTitle:string(reply, @"button")
                                                          textInputPlaceholder:string(reply, @"placeholder")]];
    }
    NSArray *buttons = [json[@"actions"] isKindOfClass:NSArray.class] ? json[@"actions"] : @[];
    for (id button in buttons) {
        if (![button isKindOfClass:NSDictionary.class])
            continue;
        NSString *actionId = string(button, @"id");
        if (actionId.length == 0)
            continue;
        // Never brings NectarLink to the front: Answer and the rest act from the banner.
        UNNotificationActionOptions options = UNNotificationActionOptionNone;
        if (flag(button, @"destructive"))
            options |= UNNotificationActionOptionDestructive;
        // On a locked Mac, macOS asks for the password first.
        if (flag(button, @"unlock"))
            options |= UNNotificationActionOptionAuthenticationRequired;
        [actions addObject:[UNNotificationAction actionWithIdentifier:actionId
                                                                title:string(button, @"title")
                                                              options:options]];
    }
    // Told when the user clears it, which dismisses it on the phone too.
    return [UNNotificationCategory categoryWithIdentifier:identifier
                                                  actions:actions
                                        intentIdentifiers:@[]
                                                  options:UNNotificationCategoryOptionCustomDismissAction];
}

// Registers the category `identifier` if it's new, then runs `then` once
// macOS has it, so the notification shows its buttons.
void withCategory(NSString *identifier, NSDictionary *json, dispatch_block_t then)
{
    NSSet<UNNotificationCategory *> *all = nil;
    @synchronized(gCategoryLock) {
        if (!gCategories[identifier]) {
            gCategories[identifier] = makeCategory(identifier, json);
            [gCategoryOrder addObject:identifier];
            while (gCategoryOrder.count > MaxCategories) {
                [gCategories removeObjectForKey:gCategoryOrder.firstObject];
                [gCategoryOrder removeObjectAtIndex:0];
            }
            all = [NSSet setWithArray:gCategories.allValues];
        }
    }
    if (!all) {
        then();
        return;
    }
    [center() setNotificationCategories:all];
    // Answered after the set above is in place.
    [center() getNotificationCategoriesWithCompletionHandler:^(NSSet<UNNotificationCategory *> *categories) {
        (void)categories;
        then();
    }];
}

// A copy of the picture at `path` for the notification: macOS moves the file
// it's given into its own store.
UNNotificationAttachment *attachment(NSString *path)
{
    if (path.length == 0)
        return nil;
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *source = [NSURL fileURLWithPath:path];
    NSURL *dir = [[NSURL fileURLWithPath:NSTemporaryDirectory()] URLByAppendingPathComponent:@"nectarlink-notifications"
                                                                                isDirectory:YES];
    [files createDirectoryAtURL:dir withIntermediateDirectories:YES attributes:nil error:nil];
    NSString *name = NSUUID.UUID.UUIDString;
    if (source.pathExtension.length > 0)
        name = [name stringByAppendingPathExtension:source.pathExtension];
    NSURL *copy = [dir URLByAppendingPathComponent:name];
    if (![files copyItemAtURL:source toURL:copy error:nil])
        return nil;
    NSError *error = nil;
    UNNotificationAttachment *picture = [UNNotificationAttachment attachmentWithIdentifier:@"picture"
                                                                                       URL:copy
                                                                                   options:nil
                                                                                     error:&error];
    if (!picture)
        [files removeItemAtURL:copy error:nil];
    return picture;
}

// Deletes the copies made for a notification that was replaced or cleared
// before macOS took them.
void removeAttachmentCopies(UNNotificationContent *content)
{
    for (UNNotificationAttachment *picture in content.attachments)
        [NSFileManager.defaultManager removeItemAtURL:picture.URL error:nil];
}

void removeWhere(NSString *device)
{
    [center() getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *delivered) {
        NSMutableArray<NSString *> *ids = [NSMutableArray array];
        for (UNNotification *n in delivered) {
            if ([string(n.request.content.userInfo, @"device") isEqualToString:device])
                [ids addObject:n.request.identifier];
        }
        if (ids.count > 0)
            [center() removeDeliveredNotificationsWithIdentifiers:ids];
    }];
    [center() getPendingNotificationRequestsWithCompletionHandler:^(NSArray<UNNotificationRequest *> *pending) {
        NSMutableArray<NSString *> *ids = [NSMutableArray array];
        for (UNNotificationRequest *r in pending) {
            if ([string(r.content.userInfo, @"device") isEqualToString:device])
                [ids addObject:r.identifier];
        }
        if (ids.count > 0)
            [center() removePendingNotificationRequestsWithIdentifiers:ids];
    }];
}

} // namespace

@implementation NLNotifyDelegate

// With NectarLink in front, its notifications still show; a quiet one goes
// straight to Notification Centre, as it does otherwise.
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions options))completionHandler
{
    (void)center;
    UNNotificationContent *content = notification.request.content;
    bool passive = false;
    if (@available(macOS 12.0, *))
        passive = content.interruptionLevel == UNNotificationInterruptionLevelPassive;
    UNNotificationPresentationOptions options = UNNotificationPresentationOptionList;
    if (!passive)
        options |= UNNotificationPresentationOptionBanner;
    if (content.sound && !passive)
        options |= UNNotificationPresentationOptionSound;
    completionHandler(options);
}

- (void)userNotificationCenter:(UNUserNotificationCenter *)center
    didReceiveNotificationResponse:(UNNotificationResponse *)response
             withCompletionHandler:(void (^)(void))completionHandler
{
    (void)center;
    NSDictionary *info = response.notification.request.content.userInfo;
    NSString *action = response.actionIdentifier;
    int32_t kind = 1;
    NSString *typed = @"";
    if ([action isEqualToString:UNNotificationDefaultActionIdentifier]) {
        kind = 0;
    } else if ([action isEqualToString:UNNotificationDismissActionIdentifier]) {
        kind = 3;
    } else if ([response isKindOfClass:UNTextInputNotificationResponse.class]) {
        kind = 2;
        NSString *userText = ((UNTextInputNotificationResponse *)response).userText;
        typed = userText ? userText : @"";
    }
    if (gOnEvent)
        gOnEvent(kind, string(info, @"device").UTF8String, string(info, @"key").UTF8String, action.UTF8String,
                 typed.UTF8String);
    completionHandler();
}

@end

extern "C" {

// Starts listening for what the user does with notifications and reads what
// macOS allows. Call once, early. False without an app bundle: nothing else
// here does anything then.
bool nl_mac_notify_start(NlNotifyEvent on_event, NlNotifyStatus on_status)
{
    @autoreleasepool {
        NSBundle *bundle = NSBundle.mainBundle;
        if (bundle.bundleIdentifier.length == 0 || ![bundle.bundlePath hasSuffix:@".app"])
            return false;
        if (gDelegate)
            return true;
        gOnEvent = on_event;
        gOnStatus = on_status;
        gCategories = [NSMutableDictionary dictionary];
        gCategoryOrder = [NSMutableArray array];
        gCategoryLock = [NSObject new];
        gPendingPost = [NSMutableDictionary dictionary];
        gPendingDevice = [NSMutableDictionary dictionary];
        gDelegate = [NLNotifyDelegate new];
        gStatus.store(StatusChecking, std::memory_order_release);
        center().delegate = gDelegate;
        readStatus(false);
        return true;
    }
}

// What macOS allows: -1 not read yet, 0 not asked yet, 1 allowed, 2 turned
// off by the user, 3 not to be had.
int32_t nl_mac_notify_status(void)
{
    return gStatus.load(std::memory_order_acquire);
}

// Reads it again: the user may have changed it in System Settings.
void nl_mac_notify_refresh(void)
{
    @autoreleasepool {
        if (gDelegate)
            readStatus(false);
    }
}

// Asks the user, once a run; macOS shows its question the first time only.
void nl_mac_notify_request(void)
{
    @autoreleasepool {
        if (!gDelegate || gAsked.exchange(true))
            return;
        [center() requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                                completionHandler:^(BOOL granted, NSError *error) {
                                    (void)granted;
                                    readStatus(error != nil);
                                }];
    }
}

// Shows a notification, or replaces the one with the same identifier. The
// request is JSON (toast.rs request_json).
void nl_mac_notify_post(const char *request_json)
{
    if (!gDelegate || !request_json)
        return;
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:request_json length:strlen(request_json)];
        id parsed = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![parsed isKindOfClass:NSDictionary.class])
            return;
        NSDictionary *json = parsed;
        NSString *identifier = string(json, @"id");
        if (identifier.length == 0)
            return;
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = string(json, @"title");
        content.subtitle = string(json, @"subtitle");
        content.body = string(json, @"body");
        content.threadIdentifier = string(json, @"thread");
        content.userInfo = @{ @"device" : string(json, @"device"), @"key" : string(json, @"key") };
        if (flag(json, @"sound"))
            content.sound = UNNotificationSound.defaultSound;
        if (@available(macOS 12.0, *))
            content.interruptionLevel = flag(json, @"passive") ? UNNotificationInterruptionLevelPassive
                                                               : UNNotificationInterruptionLevelActive;
        if (UNNotificationAttachment *picture = attachment(string(json, @"attachment")))
            content.attachments = @[ picture ];
        NSString *category = string(json, @"category");
        content.categoryIdentifier = category;
        UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:identifier
                                                                              content:content
                                                                              trigger:nil];
        NSNumber *post = nil;
        @synchronized(gCategoryLock) {
            post = @(++gPostCount);
            gPendingPost[identifier] = post;
            gPendingDevice[identifier] = string(json, @"device");
        }
        dispatch_block_t add = ^{
            bool current = false;
            @synchronized(gCategoryLock) {
                current = [gPendingPost[identifier] isEqualToNumber:post];
                if (current) {
                    [gPendingPost removeObjectForKey:identifier];
                    [gPendingDevice removeObjectForKey:identifier];
                }
            }
            if (current)
                [center() addNotificationRequest:request withCompletionHandler:nil];
            else
                removeAttachmentCopies(content);
        };
        if (category.length > 0)
            withCategory(category, json, add);
        else
            add();
    }
}

void nl_mac_notify_remove(const char *identifier)
{
    if (!gDelegate)
        return;
    @autoreleasepool {
        NSString *gone = text(identifier);
        @synchronized(gCategoryLock) {
            [gPendingPost removeObjectForKey:gone];
            [gPendingDevice removeObjectForKey:gone];
        }
        NSArray<NSString *> *ids = @[ gone ];
        [center() removeDeliveredNotificationsWithIdentifiers:ids];
        [center() removePendingNotificationRequestsWithIdentifiers:ids];
    }
}

// Removes every notification of `device` (its toast group).
void nl_mac_notify_remove_group(const char *device)
{
    if (!gDelegate)
        return;
    @autoreleasepool {
        NSString *gone = text(device);
        @synchronized(gCategoryLock) {
            NSArray<NSString *> *waiting = [gPendingDevice allKeysForObject:gone];
            [gPendingPost removeObjectsForKeys:waiting];
            [gPendingDevice removeObjectsForKeys:waiting];
        }
        removeWhere(gone);
    }
}

} // extern "C"
