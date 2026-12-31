// Linked only into the isolated QA executable. Exercise the window and its
// existing NSTextInputClient without changing the user's input source or pasteboard.
#import <AppKit/AppKit.h>

@interface TestDropSource : NSObject
@property(nonatomic, strong) NSPasteboard *draggingPasteboard;
@end
@implementation TestDropSource
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationCopy; }
@end

uint64_t gnsscope_window_check(uint64_t step) {
    @autoreleasepool {
        static TestDropSource *drag;
        NSWindow *w = nil, *settings = nil;
        for (NSWindow *win in NSApp.windows) {
            if ([win.title isEqualToString:@"GNSScope"]) w = win;
            if ([win.title isEqualToString:@"设置"] || [win.title isEqualToString:@"Settings"]) settings = win;
        }
        if (!w.isVisible) return 0;
        CGFloat height = NSHeight(w.contentView.bounds);
        NSView *root = w.contentView.superview;
        // Some AppKit SDKs declare NSTextInputClient without NSObject.
        id<NSObject, NSTextInputClient> input = (id)w.firstResponder;
        NSRange none = NSMakeRange(NSNotFound, 0);
        id<NSDraggingDestination> dest = (id)w;
        if (step >= 65536) {
            NSPoint point = NSMakePoint(step >> 16, height - (step & 65535));
            NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeMouseMoved location:point
                modifierFlags:NSEventModifierFlagOption timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber
                context:nil eventNumber:0 clickCount:0 pressure:0];
            [NSApp postEvent:event atStart:NO];
            return 1;
        }
        switch (step) {
            case 0: {
                // Each synthetic point has an individual expected response.
                [NSEvent setMouseCoalescingEnabled:NO];
                NSButton *zoom = [w standardWindowButton:NSWindowZoomButton];
                if (!zoom || NSMaxX([zoom convertRect:zoom.bounds toView:w.contentView]) >= 78) return 0;
                NSView *logo = [root hitTest:NSMakePoint(96, height-25)];
                NSView *button = [root hitTest:NSMakePoint(215, height-25)];
                return [NSStringFromClass(logo.class) isEqualToString:@"GNSScopeTitle"] && logo != button;
            }
            case 1: {
                if (![input respondsToSelector:@selector(setMarkedText:selectedRange:replacementRange:)]) return 0;
                NSRect caret = [input firstRectForCharacterRange:NSMakeRange(0, 0) actualRange:NULL];
                NSRect local = [w convertRectFromScreen:caret];
                if (NSMinX(local) < 6 || NSMaxX(local) > 232 || height-NSMinY(local) < 120 || height-NSMaxY(local) > 173) return 0;
                [input setMarkedText:@"ce'shi" selectedRange:NSMakeRange(6,0) replacementRange:none];
                return input.hasMarkedText;
            }
            case 2:
                [input insertText:@"测试#4" replacementRange:none];
                return !input.hasMarkedText;
            case 3:
                [input setMarkedText:@"zhong" selectedRange:NSMakeRange(5,0) replacementRange:none];
                [input unmarkText];
                return !input.hasMarkedText;
            case 4: {
                drag = [TestDropSource new];
                drag.draggingPasteboard = [NSPasteboard pasteboardWithUniqueName];
                NSArray *pair = @[[NSURL fileURLWithPath:@"/录制/测量 #1.ini" isDirectory:NO],
                                  [NSURL fileURLWithPath:@"/录制/测量 #1.LS4" isDirectory:NO]];
                return [drag.draggingPasteboard writeObjects:pair] && [dest draggingEntered:(id)drag] == NSDragOperationCopy;
            }
            case 5: {
                BOOL ok = [dest prepareForDragOperation:(id)drag] && [dest performDragOperation:(id)drag];
                [drag.draggingPasteboard releaseGlobally];
                drag = nil;
                return ok;
            }
            case 6: {
                if (!settings.isVisible) return 0;
                NSView *hit = [settings.contentView.superview hitTest:NSMakePoint(160, NSHeight(settings.contentView.bounds)-16)];
                if (![NSStringFromClass(hit.class) isEqualToString:@"GNSScopeTitle"]) return 0;
                [settings performClose:nil];
                return 1;
            }
            case 7:
                [w setContentSize:NSMakeSize(540,520)];
                return 1;
            case 8:
                return !settings.isVisible && NSWidth(w.contentView.bounds) == 540 && height == 520;
            case 9:
                if (@available(macOS 12.0, *)) return w.screen.maximumFramesPerSecond;
                return 0;
            case 10:
                [w performClose:nil];
                return 1;
            case 11:
                [w makeKeyAndOrderFront:nil];
                w.acceptsMouseMovedEvents = NO;
                return 1;
            case 12:
                NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
                return 1;
            case 13:
                NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
                return 1;
            case 14:
            case 15: {
                NSAppearanceName expected = step == 14 ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua;
                NSArray *choices = @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua];
                return settings.isVisible && [[w.effectiveAppearance bestMatchFromAppearancesWithNames:choices] isEqualToString:expected]
                    && [[settings.effectiveAppearance bestMatchFromAppearancesWithNames:choices] isEqualToString:expected];
            }
            case 16:
                NSApp.appearance = nil;
                return 1;
        }
        return 0;
    }
}
