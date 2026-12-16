#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <QuartzCore/QuartzCore.h>
#include <stdbool.h>

bool cp_trash(const char *path) {
    @autoreleasepool {
        NSString *name = [NSString stringWithUTF8String:path];
        if (!name) return false;
        return [[NSFileManager defaultManager] trashItemAtURL:[NSURL fileURLWithPath:name]
                                           resultingItemURL:NULL error:NULL];
    }
}

// Keep the winit-owned input view as NSWindow.contentView. All decoration
// lives in a non-interactive child below the Slint surface.
static char backdropKey, imageContext;

// A narrow light-catching rim lives in the content view of each AppKit
// lens. The window keeps all hit testing. No timer runs while the mouse rests.
@interface CirroRim : NSView
@property (nonatomic, strong) CAShapeLayer *outline;
@property (nonatomic, strong) CAGradientLayer *glint;
@property (nonatomic) CGFloat radius;
@end

@implementation CirroRim
- (BOOL)isFlipped { return YES; }

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    self.wantsLayer = YES;
    self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    _outline = [CAShapeLayer layer];
    _outline.fillColor = nil;
    _outline.strokeColor = NSColor.whiteColor.CGColor;
    _outline.lineWidth = 0.9;
    self.layer.mask = _outline;
    CAGradientLayer *rim = [CAGradientLayer layer];
    rim.frame = self.bounds;
    rim.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
    rim.startPoint = CGPointMake(0.05, 0);
    rim.endPoint = CGPointMake(0.95, 1);
    NSMutableArray *colors = [NSMutableArray array];
    for (NSNumber *alpha in @[@0.61, @0.18, @0.02, @0.07, @0.42]) {
        [colors addObject:(__bridge id)[NSColor.whiteColor colorWithAlphaComponent:alpha.doubleValue].CGColor];
    }
    rim.colors = colors;
    rim.locations = @[@0, @0.20, @0.46, @0.82, @1];
    [self.layer addSublayer:rim];
    _glint = [CAGradientLayer layer];
    _glint.type = kCAGradientLayerRadial;
    _glint.frame = self.bounds;
    _glint.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
    _glint.colors = @[(__bridge id)NSColor.whiteColor.CGColor, (__bridge id)[NSColor.whiteColor colorWithAlphaComponent:0].CGColor];
    _glint.opacity = 0.67;
    _glint.hidden = YES;
    [self.layer addSublayer:_glint];
    [self addTrackingArea:[[NSTrackingArea alloc] initWithRect:NSZeroRect
        options:NSTrackingInVisibleRect | NSTrackingActiveInKeyWindow | NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited
        owner:self userInfo:nil]];
    return self;
}

- (void)layout {
    [super layout];
    CGRect bounds = self.bounds;
    if (CGRectIsEmpty(bounds)) return;
    CGFloat inset = self.outline.lineWidth * 0.5;
    CGFloat r = MAX(0, self.radius - inset);
    CGPathRef path = CGPathCreateWithRoundedRect(CGRectInset(bounds, inset, inset), r, r, NULL);
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    self.outline.frame = bounds;
    self.outline.contentsScale = self.window.backingScaleFactor ?: 1;
    self.outline.path = path;
    [CATransaction commit];
    CGPathRelease(path);
}

- (void)mouseMoved:(NSEvent *)event {
    NSSize s = self.bounds.size;
    if (s.width <= 0 || s.height <= 0 || NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) return;
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    CGFloat reach = MIN(162, MAX(36, s.width * 0.72));
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    self.glint.startPoint = CGPointMake(p.x / s.width, p.y / s.height);
    self.glint.endPoint = CGPointMake((p.x + reach) / s.width, (p.y + reach) / s.height);
    self.glint.hidden = NO;
    [CATransaction commit];
}
- (void)mouseExited:(NSEvent *)event { self.glint.hidden = YES; }
@end

@interface CirroBackdrop : NSView
@property (nonatomic, weak) CALayer *pixels;
@property (nonatomic, strong) NSVisualEffectView *blur;
@property (nonatomic, strong) CAGradientLayer *illumination;
@property (nonatomic, strong) NSMutableDictionary<NSNumber *, NSView *> *panels;
@end

@implementation CirroBackdrop
- (NSView *)hitTest:(NSPoint)point { return nil; }
- (BOOL)isFlipped { return YES; }

// Slint's software renderer writes premultiplied BGRA. softbuffer 0.4.8
// presents those bytes as BGRX on macOS. Reuse its provider without copying
// the frame or modifying the output of any other window or renderer.
- (void)useAlpha {
    CALayer *layer = self.pixels;
    CGImageRef frame = (__bridge CGImageRef)layer.contents;
    if (!frame || CFGetTypeID(frame) != CGImageGetTypeID() ||
        CGImageGetAlphaInfo(frame) != kCGImageAlphaNoneSkipFirst ||
        CGImageGetBitsPerComponent(frame) != 8 || CGImageGetBitsPerPixel(frame) != 32 ||
        (CGImageGetBitmapInfo(frame) & kCGBitmapByteOrderMask) != kCGBitmapByteOrder32Little)
        return;
    CGImageRef image = CGImageCreate(CGImageGetWidth(frame), CGImageGetHeight(frame),
        8, 32, CGImageGetBytesPerRow(frame), CGImageGetColorSpace(frame),
        kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst,
        CGImageGetDataProvider(frame), NULL, CGImageGetShouldInterpolate(frame),
        CGImageGetRenderingIntent(frame));
    if (!image) return;
    // The new image already has alpha, so the nested notification is a no-op.
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.contents = (__bridge id)image;
    [CATransaction commit];
    CGImageRelease(image);
}

- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)object
                        change:(NSDictionary *)change context:(void *)context {
    if (context == &imageContext) [self useAlpha];
    else [super observeValueForKeyPath:path ofObject:object change:change context:context];
}

- (void)dealloc {
    [_pixels removeObserver:self forKeyPath:@"contents" context:&imageContext];
}
@end

static CALayer *softwareLayer(NSView *content) {
    for (CALayer *layer in content.layer.sublayers) {
        if ([layer isMemberOfClass:CALayer.class] && !layer.delegate && layer.geometryFlipped &&
            [layer.contentsGravity isEqual:kCAGravityTopLeft]) return layer;
    }
    return nil;
}

bool cp_lenses_available(void) {
    return NSClassFromString(@"NSGlassEffectView") != Nil &&
        !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency;
}

// Tint the light *behind* the lenses, leaving the actual glass highlights
// above it. The native compositor interpolates the theme in window space.
void cp_light(void *handle, bool dark, float red, float green, float blue) {
    if (![NSThread isMainThread] || !handle) return;
    CirroBackdrop *host = objc_getAssociatedObject((__bridge NSView *)handle, &backdropKey);
    if (!host) return;
    BOOL reduce = NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency;
    host.blur.alphaValue = reduce ? 1.0 : 0.82;
    NSColor *light = [NSColor colorWithSRGBRed:red green:green blue:blue alpha:1];
    NSColor *base = dark ? [NSColor colorWithSRGBRed:0.045 green:0.091 blue:0.12 alpha:1]
                         : [NSColor colorWithSRGBRed:0.94 green:0.98 blue:1 alpha:1];
    NSColor *glow = [base blendedColorWithFraction:dark ? 0.30 : 0.36 ofColor:light];
    NSColor *edge = [base blendedColorWithFraction:0.16 ofColor:light];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    host.illumination.colors = @[
        (__bridge id)[glow colorWithAlphaComponent:0.81].CGColor,
        (__bridge id)[edge colorWithAlphaComponent:0.62].CGColor,
        (__bridge id)[base colorWithAlphaComponent:dark ? 0.65 : 0.52].CGColor,
        (__bridge id)[base colorWithAlphaComponent:dark ? 0.40 : 0.37].CGColor,
        (__bridge id)[glow colorWithAlphaComponent:0.65].CGColor];
    [CATransaction commit];
}

bool cp_material(void *handle, bool dark) {
    if (![NSThread isMainThread] || !handle) return false;
    NSView *content = (__bridge NSView *)handle;
    NSWindow *window = content.window;
    if (!window || window.contentView != content) return false;
    window.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    CirroBackdrop *host = objc_getAssociatedObject(content, &backdropKey);
    if (host) return true;
    CALayer *layer = softwareLayer(content);
    if (!layer) return false;
    window.opaque = NO;
    window.backgroundColor = NSColor.clearColor;
    window.hasShadow = YES;
    content.layer.cornerRadius = 24;
    content.layer.masksToBounds = YES;
    host = [[CirroBackdrop alloc] initWithFrame:content.bounds];
    host.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    host.wantsLayer = YES;
    host.layer.zPosition = -1;
    host.panels = [NSMutableDictionary dictionary];
    NSVisualEffectView *frost = [[NSVisualEffectView alloc] initWithFrame:host.bounds];
    frost.material = NSVisualEffectMaterialHeaderView;
    frost.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    frost.state = NSVisualEffectStateActive;
    frost.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    host.blur = frost;
    [host addSubview:frost];
    NSView *light = [[NSView alloc] initWithFrame:host.bounds];
    light.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    CAGradientLayer *illumination = [CAGradientLayer layer];
    illumination.startPoint = CGPointMake(0.02, 0);
    illumination.endPoint = CGPointMake(0.93, 1);
    illumination.locations = @[@0, @0.21, @0.46, @0.74, @1];
    light.layer = illumination;
    light.wantsLayer = YES;
    host.illumination = illumination;
    [host addSubview:light];
    [content addSubview:host positioned:NSWindowBelow relativeTo:nil];
    objc_setAssociatedObject(content, &backdropKey, host, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    host.pixels = layer;
    [layer addObserver:host forKeyPath:@"contents" options:NSKeyValueObservingOptionInitial context:&imageContext];
    return true;
}

// Slint supplies bounds in window points, including updated positions after
// the sidebar is collapsed. A zero width removes an unused glass surface.
void cp_panel(void *handle, int role, float x, float y, float width, float height, float radius) {
    if (![NSThread isMainThread] || !handle) return;
    CirroBackdrop *host = objc_getAssociatedObject((__bridge NSView *)handle, &backdropKey);
    if (!host) return;
    NSView *panel = host.panels[@(role)];
    Class glass = NSClassFromString(@"NSGlassEffectView");
    if (width <= 0 || height <= 0 || !cp_lenses_available()) {
        [panel removeFromSuperview];
        [host.panels removeObjectForKey:@(role)];
        return;
    }
    NSRect frame = NSMakeRect(x, y, width, height);
    if (!panel) {
        panel = [[glass alloc] initWithFrame:frame];
        // NSGlassEffectViewStyleClear. Resolve at runtime for pre-Tahoe SDKs.
        [panel setValue:@1 forKey:@"style"];
        [panel setValue:@(radius) forKey:@"cornerRadius"];
        if (role != 0 && [panel respondsToSelector:NSSelectorFromString(@"setEffectIsInteractive:")]) {
            [panel setValue:@YES forKey:@"effectIsInteractive"];
        }
        CirroRim *rim = [[CirroRim alloc] initWithFrame:panel.bounds];
        rim.radius = radius;
        [panel setValue:rim forKey:@"contentView"];
        [host addSubview:panel];
        host.panels[@(role)] = panel;
    } else if (!NSEqualRects(panel.frame, frame)) {
        panel.frame = frame;
    }
}

// Verify real frames, not just the existence of the native glass class.
bool cp_frame_has_alpha(void *handle) {
    if (![NSThread isMainThread] || !handle) return false;
    CirroBackdrop *host = objc_getAssociatedObject((__bridge NSView *)handle, &backdropKey);
    CGImageRef image = (__bridge CGImageRef)host.pixels.contents;
    return image && CFGetTypeID(image) == CGImageGetTypeID() &&
        CGImageGetAlphaInfo(image) == kCGImageAlphaPremultipliedFirst;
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
