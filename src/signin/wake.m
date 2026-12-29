#import <AppKit/AppKit.h>

// Keep the winit delegate intact. Only a fixed, parameter-free wake-up is accepted.
@interface AniTrackTrial : NSObject
@end
static BOOL pending;
@implementation AniTrackTrial
- (void)handleURL:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSString *url = [[event paramDescriptorForKeyword:keyDirectObject] stringValue];
    if ([url isEqualToString:@"dev.4ndrs.anitrack.trial:/signin"]) {
        pending = YES;
    }
}
@end

void trial_install(void) {
    static AniTrackTrial *handler;
    handler = [AniTrackTrial new];
    [[NSAppleEventManager sharedAppleEventManager] setEventHandler:handler
        andSelector:@selector(handleURL:reply:) forEventClass:kInternetEventClass
        andEventID:kAEGetURL];
}

int trial_take_wake(void) {
    BOOL value = pending;
    pending = NO;
    return value;
}
