#import <AppKit/AppKit.h>

// Keep the winit delegate intact. Rust validates and copies the reply synchronously.
@interface AniTrackSignIn : NSObject
@property(nonatomic) size_t maxBytes;
@property(nonatomic) void (*receive)(const void *, size_t);
@end

@implementation AniTrackSignIn
- (void)handleURL:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSString *url = [[event paramDescriptorForKeyword:keyDirectObject] stringValue];
    if (url.length == 0 || url.length > self.maxBytes) {
        return;
    }
    NSData *data = [url dataUsingEncoding:NSUTF8StringEncoding];
    if (data.length > 0 && data.length <= self.maxBytes) {
        self.receive(data.bytes, data.length);
    }
}
@end

void signin_install(size_t maxBytes, void (*receive)(const void *, size_t)) {
    static AniTrackSignIn *handler;
    handler = [AniTrackSignIn new];
    handler.maxBytes = maxBytes;
    handler.receive = receive;
    [[NSAppleEventManager sharedAppleEventManager] setEventHandler:handler
        andSelector:@selector(handleURL:reply:) forEventClass:kInternetEventClass
        andEventID:kAEGetURL];
}
