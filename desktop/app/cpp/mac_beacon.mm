// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The PC's Bluetooth beacon on macOS (#862). macOS doesn't let an app put
// manufacturer data in an advert, so the beacon is a service UUID that
// changes every 15 minutes (`nectarlink_core::beacon::uuid`). Everything runs
// on one serial queue; the functions below only hand work to it.

#import <CoreBluetooth/CoreBluetooth.h>
#import <Foundation/Foundation.h>

#include <cstdint>
#include <cstring>

// What `mac_beacon_state` returns. Matches `state` in mac/ble_beacon.rs.
enum : int32_t {
    BeaconUnknown = 0,
    BeaconReady = 1,
    BeaconBroadcasting = 2,
    BeaconNoAdapter = 3,
    BeaconBtOff = 4,
    BeaconCantAdvertise = 5,
};

@interface NLBeacon : NSObject <CBPeripheralManagerDelegate>
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic, strong) CBPeripheralManager *manager;
// The UUID to broadcast, or nil for none.
@property(nonatomic, strong) CBUUID *wanted;
// The UUID macOS said it's broadcasting.
@property(nonatomic, strong) CBUUID *advertising;
// The UUID asked of macOS that it hasn't said it broadcasts yet.
@property(nonatomic, strong) CBUUID *starting;
@property(nonatomic) BOOL failed;
@property(atomic) int32_t state;
@end

@implementation NLBeacon

- (instancetype)init
{
    if ((self = [super init])) {
        _queue = dispatch_queue_create("app.nectarlink.beacon", DISPATCH_QUEUE_SERIAL);
        _state = BeaconUnknown;
    }
    return self;
}

// On the queue.
- (void)want:(CBUUID *)uuid
{
    self.wanted = uuid;
    // Created when first needed: creating it can ask the user for Bluetooth
    // access, which nobody should see before a phone wants the beacon.
    if (!self.manager && uuid) {
        self.manager = [[CBPeripheralManager alloc] initWithDelegate:self queue:self.queue options:nil];
        return; // Synced once macOS says what state Bluetooth is in.
    }
    [self sync];
}

// On the queue.
- (void)sync
{
    CBPeripheralManager *manager = self.manager;
    if (!manager)
        return;
    switch (manager.state) {
    case CBManagerStatePoweredOn:
        break;
    case CBManagerStatePoweredOff:
        self.advertising = nil;
        self.state = BeaconBtOff;
        return;
    case CBManagerStateUnsupported:
        self.advertising = nil;
        self.state = BeaconNoAdapter;
        return;
    case CBManagerStateUnauthorized:
        self.advertising = nil;
        self.state = BeaconCantAdvertise;
        return;
    default:
        // Resetting or not known yet: macOS calls back when it settles.
        return;
    }
    if (self.wanted && [self.wanted isEqual:self.advertising] && manager.isAdvertising)
        return;
    // Already asked for: macOS says when it's started.
    if (self.wanted && [self.wanted isEqual:self.starting])
        return;
    // Also one asked for and not confirmed yet: macOS may still start it.
    if (manager.isAdvertising || self.advertising || self.starting)
        [manager stopAdvertising];
    self.advertising = nil;
    self.starting = nil;
    if (!self.wanted) {
        self.state = self.failed ? BeaconCantAdvertise : BeaconReady;
        return;
    }
    self.starting = self.wanted;
    [manager startAdvertising:@{CBAdvertisementDataServiceUUIDsKey : @[ self.wanted ]}];
}

- (void)peripheralManagerDidUpdateState:(CBPeripheralManager *)peripheral
{
    (void)peripheral;
    self.advertising = nil;
    self.starting = nil;
    [self sync];
}

- (void)peripheralManagerDidStartAdvertising:(CBPeripheralManager *)peripheral error:(NSError *)error
{
    (void)peripheral;
    CBUUID *started = self.starting;
    self.starting = nil;
    if (error) {
        NSLog(@"NectarLink: can't broadcast the Bluetooth beacon: %@", error.localizedDescription);
        self.failed = YES;
        self.advertising = nil;
        self.state = BeaconCantAdvertise;
        return;
    }
    self.failed = NO;
    self.advertising = started;
    // Wanted something else (or nothing) since it was asked for: what's
    // broadcast now is stopped or replaced.
    if (!started || ![self.wanted isEqual:started]) {
        [self sync];
        return;
    }
    self.state = BeaconBroadcasting;
}

@end

static NLBeacon *beacon()
{
    static NLBeacon *shared = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        shared = [[NLBeacon alloc] init];
    });
    return shared;
}

extern "C" {

// Broadcasts the 16-byte service UUID at `uuid`, or nothing when it's null.
void mac_beacon_set(const uint8_t *uuid)
{
    @autoreleasepool {
        NLBeacon *b = beacon();
        CBUUID *wanted = nil;
        if (uuid) {
            NSData *bytes = [NSData dataWithBytes:uuid length:16];
            wanted = [CBUUID UUIDWithData:bytes];
        }
        dispatch_async(b.queue, ^{
            [b want:wanted];
        });
    }
}

// What the beacon can do now (the values above).
int32_t mac_beacon_state(void)
{
    @autoreleasepool {
        return beacon().state;
    }
}

} // extern "C"
