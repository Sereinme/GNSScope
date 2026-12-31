// macOS integration check. Use a private pasteboard and a disposable window.
#import <AppKit/AppKit.h>
#include <assert.h>

extern uint64_t gnsscope_drop_poll(uint64_t mode, uint8_t *out, size_t capacity);
extern uint32_t gnsscope_system_theme(void);
@interface Source : NSObject <NSWindowDelegate>
@property(nonatomic, strong) NSPasteboard *draggingPasteboard;
@property(nonatomic) BOOL closed;
@end
@implementation Source
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationCopy; }
- (BOOL)windowShouldClose:(NSWindow *)sender { _closed = YES; return NO; }
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        assert(gnsscope_system_theme() == 2);
        NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        assert(gnsscope_system_theme() == 1);
        NSApp.appearance = nil;
        NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
            NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable | NSWindowStyleMaskFullSizeContentView;
        NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 600, 540)
            styleMask:style backing:NSBackingStoreBuffered defer:NO];
        w.titlebarAppearsTransparent = YES;
        w.titleVisibility = NSWindowTitleHidden;
        w.releasedWhenClosed = NO;
        w.title = @"GNSScope";
        NSView *surface = [[NSView alloc] initWithFrame:w.contentView.bounds];
        [w.contentView addSubview:surface];
        [w.contentView.superview layoutSubtreeIfNeeded];
        NSButton *last = [w standardWindowButton:NSWindowZoomButton];
        NSRect end = [last convertRect:last.bounds toView:w.contentView];
        CGFloat height = NSHeight(w.contentView.bounds);
        printf("chrome %.0f pt, traffic lights end at %.0f pt\n", height - NSHeight(w.contentLayoutRect), NSMaxX(end));
        assert(NSMaxX(end) < 78);
        Source *drag = [Source new];
        w.delegate = drag;
        NSPasteboard *p = [NSPasteboard pasteboardWithUniqueName];
        drag.draggingPasteboard = p;
        NSString *a = @"/A folder/星 #1.ini", *b = @"/A folder/星 #1.LS4";
        NSArray *pair = @[[NSURL fileURLWithPath:a isDirectory:NO], [NSURL fileURLWithPath:b isDirectory:NO]];
        assert([p writeObjects:pair]);
        uint8_t data[8192];
        assert(gnsscope_drop_poll(1, data, sizeof data) == 0);
        assert(w.delegate != drag);
        NSView *title = w.contentView.subviews.lastObject;
        assert(title != surface && [title hitTest:NSMakePoint(90, height - 20)] == title);
        assert(![title hitTest:NSMakePoint(120, height - 20)] && ![title hitTest:NSMakePoint(60, height - 10)]);
        assert([title hitTest:NSMakePoint(400, height - 7)]);
        [w setContentSize:NSMakeSize(900,600)];
        assert([title hitTest:NSMakePoint(180, 575)] && ![title hitTest:NSMakePoint(216, 575)]);
        id<NSDraggingDestination> dest = (id)w;
        assert([dest draggingEntered:(id)drag] == NSDragOperationCopy);
        assert(gnsscope_drop_poll(1, data, sizeof data) == 1);
        [dest draggingExited:(id)drag];
        assert(gnsscope_drop_poll(1, data, sizeof data) == 0);
        assert([dest draggingEntered:(id)drag] == NSDragOperationCopy);
        assert([dest prepareForDragOperation:(id)drag]);
        assert([dest performDragOperation:(id)drag]);
        size_t n = strlen(a.UTF8String) + 1;
        assert(gnsscope_drop_poll(1, data, sizeof data) == 2 + n + strlen(b.UTF8String) + 1);
        assert(!strcmp((char *)data, a.UTF8String) && !strcmp((char *)data + n, b.UTF8String));
        assert(gnsscope_drop_poll(1, data, sizeof data) == 0);
        assert([dest draggingEntered:(id)drag] == NSDragOperationCopy);
        assert([dest performDragOperation:(id)drag]);
        assert(gnsscope_drop_poll(1, data, 1) == 2);
        [p clearContents];
        assert([p setString:@"file://remote-host/recording.dat" forType:NSPasteboardTypeFileURL]);
        assert([dest draggingEntered:(id)drag] == NSDragOperationCopy);
        assert(![dest performDragOperation:(id)drag]);
        [p clearContents];
        assert([p writeObjects:pair]);
        assert([dest draggingEntered:(id)drag] == NSDragOperationCopy);
        assert(gnsscope_drop_poll(0, data, sizeof data) == 0);
        assert(![title hitTest:NSMakePoint(90,575)]);
        assert(![dest prepareForDragOperation:(id)drag]);
        assert([dest draggingEntered:(id)drag] == NSDragOperationNone);
        assert(![w.delegate windowShouldClose:w] && drag.closed);
        assert(gnsscope_drop_poll(2, data, sizeof data) == 0 && w.delegate == drag);
        assert(w.contentView.subviews.lastObject == surface);
        [p releaseGlobally];
        [w close];
        puts("AppKit window accepted Unicode pair, hover, exit, modal guard and delegate handoff");
    }
}
