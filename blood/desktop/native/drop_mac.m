// Blood v0.0.28 reserves CAP_FILE_DROP but does not yet deliver file URLs.
// AppKit calls the window delegate on the main thread. Retain a single
// bounded drop until the next Blood turn. No filesystem I/O on hover.
#import <AppKit/AppKit.h>

// Blood explicitly themes each window. The application itself continues to
// follow macOS, even while a window has a dark or light override.
uint32_t gnsscope_system_theme(void) {
    if (![NSThread isMainThread]) return 0;
    @autoreleasepool {
        NSAppearance *ap = NSApplication.sharedApplication.effectiveAppearance;
        NSAppearanceName name = [ap bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
        if ([name isEqualToString:NSAppearanceNameDarkAqua]) return 2;
        return [name isEqualToString:NSAppearanceNameAqua] ? 1 : 0;
    }
}

// The Metal surface covers the title bar. Only claim the noninteractive
// logo and upper margin, leaving the traffic lights and all buttons alone.
@interface GNSScopeTitle : NSView
@property(nonatomic) BOOL settings;
@end

@implementation GNSScopeTitle
- (NSView *)hitTest:(NSPoint)point {
    if (self.isHidden || !NSPointInRect(point, self.frame)) return nil;
    CGFloat x = point.x - NSMinX(self.frame), y = NSMaxY(self.frame) - point.y;
    if (x < 78 || x > self.frame.size.width - 8 || y < 4) return nil;
    if (_settings) return y < 32 ? self : nil;
    CGFloat logo = self.frame.size.width >= 720 ? 190 : 110;
    return y < 8 || (y < 44 && x < logo) ? self : nil;
}
- (void)mouseDown:(NSEvent *)event {
    if (event.clickCount == 2) [self.window performZoom:nil];
    else [self.window performWindowDragWithEvent:event];
}
@end

static GNSScopeTitle *addTitle(NSWindow *window, BOOL settings) {
    NSView *root = window.contentView;
    GNSScopeTitle *title = [[GNSScopeTitle alloc] initWithFrame:
        NSMakeRect(0, NSHeight(root.bounds) - 50, NSWidth(root.bounds), 50)];
    title.settings = settings;
    title.autoresizingMask = NSViewWidthSizable | NSViewMinYMargin;
    [root addSubview:title];
    return title;
}

@interface GNSScopeDrop : NSObject <NSWindowDelegate, NSDraggingDestination>
@property(nonatomic, weak) NSWindow *window;
@property(nonatomic, strong) id<NSWindowDelegate> owner;
@property(nonatomic, strong) NSData *paths;
@property(nonatomic, weak) GNSScopeTitle *title, *settingsTitle;
@property(nonatomic) BOOL enabled, over;
@end

@implementation GNSScopeDrop
// A drag pasteboard change need not deliver an NSEvent to Blood. Wake its
// existing AppKit wait once per edge instead of polling the window at 60 Hz.
- (void)wake {
    NSEvent *event = [NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0];
    [NSApp postEvent:event atStart:NO];
}
- (BOOL)respondsToSelector:(SEL)selector {
    return [super respondsToSelector:selector] || [_owner respondsToSelector:selector];
}
- (id)forwardingTargetForSelector:(SEL)selector {
    return [_owner respondsToSelector:selector] ? _owner : [super forwardingTargetForSelector:selector];
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    _over = _enabled && !_paths && !_window.attachedSheet && (sender.draggingSourceOperationMask & NSDragOperationCopy)
        && [sender.draggingPasteboard.types containsObject:NSPasteboardTypeFileURL];
    if (_over) [self wake];
    return _over ? NSDragOperationCopy : NSDragOperationNone;
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender {
    return _over && _enabled ? NSDragOperationCopy : NSDragOperationNone;
}
- (void)draggingExited:(id<NSDraggingInfo>)sender { if (_over) [self wake]; _over = NO; }
- (void)draggingEnded:(id<NSDraggingInfo>)sender { [self draggingExited:sender]; }
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)sender { return _enabled && _over; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    if (!_over) return NO;
    [self draggingExited:sender];
    if (!_enabled || _paths || _window.attachedSheet || !(sender.draggingSourceOperationMask & NSDragOperationCopy)) return NO;
    NSMutableData *bytes = [NSMutableData data];
    unsigned count = 0;
    for (NSPasteboardItem *item in sender.draggingPasteboard.pasteboardItems) {
        NSString *value = [item stringForType:NSPasteboardTypeFileURL];
        if (!value) continue;
        NSURL *url = [NSURL URLWithString:value];
        if (!url.isFileURL || (url.host.length && ![url.host isEqualToString:@"localhost"])) return NO;
        NSString *path = url.path;
        if (!path.isAbsolutePath || [path rangeOfString:@"\0"].location != NSNotFound) return NO;
        NSData *utf8 = [path dataUsingEncoding:NSUTF8StringEncoding];
        if (!utf8.length || utf8.length > 8192) return NO;
        [bytes appendData:utf8];
        [bytes appendBytes:"\0" length:1];
        if (++count == 3) break; // Blood only needs to distinguish 1, 2, or more.
    }
    if (!bytes.length) return NO;
    _paths = bytes;
    return YES;
}
@end

// 0 idle, 1 hover, 2 invalid, 2 + n for n bytes of NUL-terminated UTF-8.
uint64_t gnsscope_drop_poll(uint64_t mode, uint8_t *out, size_t capacity) {
    static GNSScopeDrop *drop;
    if (![NSThread isMainThread]) return 0;
    @autoreleasepool {
        if (mode == 2) {
            NSWindow *w = drop.window;
            [drop.title removeFromSuperview];
            [drop.settingsTitle removeFromSuperview];
            if (w && w.delegate == drop) {
                [w unregisterDraggedTypes];
                w.delegate = drop.owner;
            }
            drop = nil;
            return 0;
        }
        if (!drop.window) {
            for (NSWindow *w in NSApp.windows) {
                if (![w.title isEqualToString:@"GNSScope"] || w.isSheet) continue;
                drop = [GNSScopeDrop new];
                drop.window = w;
                drop.owner = w.delegate;
                w.delegate = drop;
                drop.title = addTitle(w, NO);
                [w registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
                break;
            }
        }
        if ((mode & 4) && !drop.settingsTitle.window) {
            for (NSWindow *w in NSApp.windows) {
                if (w.isSheet || !([w.title isEqualToString:@"Settings"] || [w.title isEqualToString:@"设置"])) continue;
                drop.settingsTitle = addTitle(w, YES);
                break;
            }
        }
        drop.enabled = (mode & 1) != 0;
        drop.title.hidden = !drop.enabled;
        if (!drop.enabled) { drop.over = NO; drop.paths = nil; return 0; }
        if (!drop.paths) return drop.over ? 1 : 0;
        NSData *data = drop.paths;
        drop.paths = nil;
        if (data.length > capacity) return 2;
        memcpy(out, data.bytes, data.length);
        return 2 + data.length;
    }
}
