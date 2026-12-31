// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The doorbell's Bluetooth service on macOS (docs/protocol/doorbell.md):
// iPhones connect, say who they are, and are notified. macOS gives an app no
// say in who finds the service: it's advertised for as long as it runs.
// Everything happens on one serial queue; the functions below hand work to it.

#import <CoreBluetooth/CoreBluetooth.h>
#import <Foundation/Foundation.h>

#include <cstdint>

// What `mac_doorbell_state` returns. Matches `state` in mac/doorbell.rs.
enum : int32_t {
    DoorbellStarting = 0,
    DoorbellRuns = 1,
    DoorbellOff = 2,
    DoorbellMissing = 3,
    DoorbellFailed = 4,
};

// In mac/doorbell.rs. `from` is what macOS calls the device.
extern "C" bool nectarlink_doorbell_hello(const char *from, const uint8_t *bytes, uintptr_t length);
extern "C" void nectarlink_doorbell_gone(const char *from);

@interface NLDoorbell : NSObject <CBPeripheralManagerDelegate>
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic, strong) CBPeripheralManager *manager;
@property(nonatomic, strong) CBUUID *serviceId;
@property(nonatomic, strong) CBUUID *ringId;
@property(nonatomic, strong) CBUUID *helloId;
@property(nonatomic, strong) CBMutableCharacteristic *ring;
@property(nonatomic, strong) NSMutableDictionary<NSString *, CBCentral *> *here;
// Rings macOS had no room for: [device, bytes].
@property(nonatomic, strong) NSMutableArray<NSArray *> *waiting;
@property(atomic) int32_t state;
@end

@implementation NLDoorbell

- (instancetype)init
{
    if ((self = [super init])) {
        _queue = dispatch_queue_create("app.nectarlink.doorbell", DISPATCH_QUEUE_SERIAL);
        _here = [NSMutableDictionary dictionary];
        _waiting = [NSMutableArray array];
        _state = DoorbellStarting;
    }
    return self;
}

// On the queue.
- (void)startWith:(NSString *)service ring:(NSString *)ring hello:(NSString *)hello
{
    [self stop];
    self.serviceId = [CBUUID UUIDWithString:service];
    self.ringId = [CBUUID UUIDWithString:ring];
    self.helloId = [CBUUID UUIDWithString:hello];
    self.state = DoorbellStarting;
    // Can ask the user for Bluetooth access. Not to turn Bluetooth on: this is
    // tried again for as long as it's off.
    self.manager =
        [[CBPeripheralManager alloc] initWithDelegate:self
                                                queue:self.queue
                                              options:@{CBPeripheralManagerOptionShowPowerAlertKey : @NO}];
}

// On the queue.
- (void)stop
{
    self.manager.delegate = nil;
    [self.manager stopAdvertising];
    [self.manager removeAllServices];
    self.manager = nil;
    self.ring = nil;
    [self.here removeAllObjects];
    [self.waiting removeAllObjects];
}

// On the queue.
- (void)everyoneIsGone
{
    NSArray<NSString *> *gone = self.here.allKeys;
    [self.here removeAllObjects];
    [self.waiting removeAllObjects];
    for (NSString *from in gone)
        nectarlink_doorbell_gone(from.UTF8String);
}

- (void)peripheralManagerDidUpdateState:(CBPeripheralManager *)peripheral
{
    switch (peripheral.state) {
    case CBManagerStatePoweredOn:
        break;
    case CBManagerStatePoweredOff:
        self.state = DoorbellOff;
        [self everyoneIsGone];
        return;
    case CBManagerStateUnsupported:
    case CBManagerStateUnauthorized:
        self.state = DoorbellMissing;
        [self everyoneIsGone];
        return;
    default:
        // Resetting or not known yet: macOS calls back when it settles.
        return;
    }
    // Everything starts anew with Bluetooth.
    [peripheral removeAllServices];
    self.ring = [[CBMutableCharacteristic alloc] initWithType:self.ringId
                                                   properties:CBCharacteristicPropertyNotifyEncryptionRequired
                                                        value:nil
                                                  permissions:CBAttributePermissionsReadEncryptionRequired];
    CBMutableCharacteristic *hello =
        [[CBMutableCharacteristic alloc] initWithType:self.helloId
                                           properties:CBCharacteristicPropertyWrite
                                                value:nil
                                          permissions:CBAttributePermissionsWriteEncryptionRequired];
    CBMutableService *service = [[CBMutableService alloc] initWithType:self.serviceId primary:YES];
    service.characteristics = @[ self.ring, hello ];
    [peripheral addService:service];
}

- (void)peripheralManager:(CBPeripheralManager *)peripheral
            didAddService:(CBService *)service
                    error:(NSError *)error
{
    (void)service;
    if (error) {
        NSLog(@"NectarLink: can't add the doorbell's service: %@", error.localizedDescription);
        self.state = DoorbellFailed;
        return;
    }
    [peripheral startAdvertising:@{CBAdvertisementDataServiceUUIDsKey : @[ self.serviceId ]}];
}

- (void)peripheralManagerDidStartAdvertising:(CBPeripheralManager *)peripheral error:(NSError *)error
{
    (void)peripheral;
    if (error)
        NSLog(@"NectarLink: can't advertise the doorbell: %@", error.localizedDescription);
    self.state = error ? DoorbellFailed : DoorbellRuns;
}

- (void)peripheralManager:(CBPeripheralManager *)peripheral
    didReceiveWriteRequests:(NSArray<CBATTRequest *> *)requests
{
    CBATTRequest *request = requests.firstObject;
    if (!request)
        return;
    bool known = false;
    if (requests.count == 1 && request.offset == 0 && [request.characteristic.UUID isEqual:self.helloId]) {
        NSString *from = request.central.identifier.UUIDString;
        NSData *value = request.value ?: [NSData data];
        // There before it's said: a ring can follow at once.
        self.here[from] = request.central;
        known = nectarlink_doorbell_hello(from.UTF8String, static_cast<const uint8_t *>(value.bytes),
                                          value.length);
        if (!known)
            [self.here removeObjectForKey:from];
    }
    // The first error an app may give a meaning: this PC doesn't know the hello.
    [peripheral respondToRequest:request
                      withResult:known ? CBATTErrorSuccess : static_cast<CBATTError>(0x80)];
}

- (void)peripheralManager:(CBPeripheralManager *)peripheral
                         central:(CBCentral *)central
    didUnsubscribeFromCharacteristic:(CBCharacteristic *)characteristic
{
    (void)peripheral;
    (void)characteristic;
    NSString *from = central.identifier.UUIDString;
    if (!self.here[from])
        return;
    [self.here removeObjectForKey:from];
    nectarlink_doorbell_gone(from.UTF8String);
}

- (void)peripheralManagerIsReadyToUpdateSubscribers:(CBPeripheralManager *)peripheral
{
    (void)peripheral;
    NSArray<NSArray *> *waiting = [self.waiting copy];
    [self.waiting removeAllObjects];
    for (NSArray *ring in waiting)
        [self ring:ring[0] with:ring[1]];
}

// On the queue.
- (void)ring:(NSString *)to with:(NSData *)bytes
{
    CBCentral *central = self.here[to];
    if (!central || !self.ring || !self.manager)
        return;
    if (![self.manager updateValue:bytes forCharacteristic:self.ring onSubscribedCentrals:@[ central ]])
        [self.waiting addObject:@[ to, bytes ]];
}

@end

static NLDoorbell *doorbell()
{
    static NLDoorbell *shared = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        shared = [[NLDoorbell alloc] init];
    });
    return shared;
}

extern "C" {

// Starts the service with these UUIDs, given as text.
void mac_doorbell_start(const char *service, const char *ring, const char *hello)
{
    @autoreleasepool {
        NLDoorbell *d = doorbell();
        NSString *serviceId = @(service);
        NSString *ringId = @(ring);
        NSString *helloId = @(hello);
        d.state = DoorbellStarting;
        dispatch_async(d.queue, ^{
            [d startWith:serviceId ring:ringId hello:helloId];
        });
    }
}

void mac_doorbell_stop(void)
{
    @autoreleasepool {
        NLDoorbell *d = doorbell();
        dispatch_async(d.queue, ^{
            [d stop];
        });
    }
}

// How the service stands (the values above).
int32_t mac_doorbell_state(void)
{
    @autoreleasepool {
        return doorbell().state;
    }
}

// Notifies the device macOS calls `to`.
void mac_doorbell_ring(const char *to, const uint8_t *bytes, uintptr_t length)
{
    @autoreleasepool {
        NLDoorbell *d = doorbell();
        NSString *from = @(to);
        NSData *ring = [NSData dataWithBytes:bytes length:length];
        dispatch_async(d.queue, ^{
            [d ring:from with:ring];
        });
    }
}

} // extern "C"
