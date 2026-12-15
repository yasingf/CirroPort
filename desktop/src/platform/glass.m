#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <QuartzCore/QuartzCore.h>
#include <stdbool.h>

// winit owns NSWindow.contentView and casts it back to WinitView for
// cursor and input operations. Decorate that view without replacing it.
// A purely decorative subview must never intercept an event for winit.
@interface CirroBackdrop : NSView
@end
@implementation CirroBackdrop
- (NSView *)hitTest:(NSPoint)point { return nil; }
@end

// Resolve the Tahoe class at run time to support older deployment targets and SDKs.
bool cp_material(void *handle, bool dark) {
    if (![NSThread isMainThread] || !handle) return false;
    NSView *content = (__bridge NSView *)handle;
    NSWindow *window = content.window;
    if (!window || window.contentView != content) return false;
    window.opaque = NO;
    window.backgroundColor = NSColor.clearColor;
    window.hasShadow = YES;
    window.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    static char key;
    if (objc_getAssociatedObject(content, &key)) return true;
    Class glass = NSClassFromString(@"NSGlassEffectView");
    BOOL reduce = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency;
    NSView *surface;
    if (glass && !reduce) {
        surface = [[glass alloc] initWithFrame:content.bounds];
        if ([surface respondsToSelector:NSSelectorFromString(@"setCornerRadius:")]) {
            [surface setValue:@24.0 forKey:@"cornerRadius"];
        }
    } else {
        NSVisualEffectView *frost = [[NSVisualEffectView alloc] initWithFrame:content.bounds];
        frost.material = NSVisualEffectMaterialSidebar;
        frost.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        frost.state = NSVisualEffectStateActive;
        surface = frost;
    }
    surface.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    // Slint's software renderer draws into a separate sublayer at z = 0.
    // Keep both the glass and the older vibrancy fallback behind it.
    content.wantsLayer = YES;
    content.layer.cornerRadius = 24;
    content.layer.masksToBounds = YES;
    CirroBackdrop *host = [[CirroBackdrop alloc] initWithFrame:content.bounds];
    host.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    host.wantsLayer = YES;
    host.layer.zPosition = -1;
    surface.frame = host.bounds;
    [host addSubview:surface];
    [content addSubview:host positioned:NSWindowBelow relativeTo:nil];
    objc_setAssociatedObject(content, &key, host, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    return true;
}
bool cp_reduce_motion(void) {return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;}

static void (*openTransfers)(void);
@interface CirroStatusHandler : NSObject
- (void)showTransfers:(id)sender;
@end
@implementation CirroStatusHandler
- (void)showTransfers:(id)sender { if(openTransfers) openTransfers(); }
@end
void cp_status(const char *speed,void (*clicked)(void)) {
    static NSStatusItem *item;
    static CirroStatusHandler *handler;
    if (!item) {
        item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        handler = [CirroStatusHandler new];
        item.button.target = handler;
        item.button.action = @selector(showTransfers:);
        item.button.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightMedium];
    }
    openTransfers = clicked;
    item.button.title = [NSString stringWithUTF8String:speed];
}

#import <Security/Security.h>

static NSDictionary *cp_keychain_query(void) {
    return @{ (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
              (__bridge id)kSecAttrService: @"io.github.yasingf.CirroPort",
              (__bridge id)kSecAttrAccount: @"baidu" };
}

bool cp_keychain_read(void (*copy)(void *, const void *, size_t), void *dst) {
    NSMutableDictionary *query = [cp_keychain_query() mutableCopy];
    query[(__bridge id)kSecReturnData] = @YES;
    CFTypeRef result = NULL;
    OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
    if (status == errSecItemNotFound) return true;
    if (status != errSecSuccess) return false;
    NSData *data = CFBridgingRelease(result);
    copy(dst, data.bytes, data.length);
    return true;
}

bool cp_keychain_write(const void *bytes, size_t length) {
    NSMutableDictionary *query = [cp_keychain_query() mutableCopy];
    if (!length) {
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        return status == errSecSuccess || status == errSecItemNotFound;
    }
    NSDictionary *attrs = @{ (__bridge id)kSecValueData: [NSData dataWithBytes:bytes length:length] };
    OSStatus status = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)attrs);
    if (status != errSecItemNotFound) return status == errSecSuccess;
    [query addEntriesFromDictionary:attrs];
    return SecItemAdd((__bridge CFDictionaryRef)query, NULL) == errSecSuccess;
}
