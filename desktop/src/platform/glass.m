#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <QuartzCore/QuartzCore.h>
#include <stdbool.h>

// Resolve the Tahoe class at run time to support older deployment targets and SDKs.
bool cp_material(void *handle, bool dark) {
    NSView *content = (__bridge NSView *)handle;
    if (!content.window) return false;
    NSWindow *window = content.window;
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
    NSView *host = [[NSView alloc] initWithFrame:content.bounds];
    host.wantsLayer = YES;
    host.layer.cornerRadius = 24;
    host.layer.masksToBounds = YES;
    [host addSubview:surface];
    content.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    window.contentView = host;
    [host addSubview:content];
    [window makeFirstResponder:content];
    objc_setAssociatedObject(content,&key,surface,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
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
