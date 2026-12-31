// Exercise the packaged application through LaunchServices. Do not activate
// the app, alter recent items or send any action to a pre-existing instance.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>

static BOOL waitFor(NSTimeInterval seconds, BOOL (^ready)(void)) {
    NSTimeInterval end = NSProcessInfo.processInfo.systemUptime + seconds;
    while (!ready()) {
        if (NSProcessInfo.processInfo.systemUptime >= end) return NO;
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
    }
    return YES;
}

static BOOL windowFor(pid_t pid) {
    @autoreleasepool {
        NSArray *rows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
        for (NSDictionary *row in rows) {
            if ([row[(id)kCGWindowOwnerPID] intValue] != pid || [row[(id)kCGWindowLayer] integerValue]) continue;
            // Stage Manager can scale inactive windows into thumbnails. The
            // in-process window test checks the actual content dimensions.
            CGRect rect;
            if (CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)row[(id)kCGWindowBounds], &rect)
                && !CGRectIsEmpty(rect)) return YES;
        }
    }
    return NO;
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc != 3) return 2;
        NSURL *url = [NSURL fileURLWithPath:@(argv[1]) isDirectory:YES];
        NSString *db = @(argv[2]);
        NSString *identity = @"org.gnsscope.blood";
        if (![[NSBundle bundleWithURL:url].bundleIdentifier isEqual:identity] || !db.isAbsolutePath) return 3;
        NSArray *prior = [NSRunningApplication runningApplicationsWithBundleIdentifier:identity];
        NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
        config.activates = NO;
        config.addsToRecentItems = NO;
        config.createsNewApplicationInstance = YES;
        config.promptsUserIfNeeded = NO;
        config.environment = @{@"GNSSCOPE_BLOOD_LIBRARY":db, @"BLOOD_THREADS":@"4"};
        __block NSRunningApplication *app = nil;
        __block NSError *error = nil;
        [NSWorkspace.sharedWorkspace openApplicationAtURL:url configuration:config
            completionHandler:^(NSRunningApplication *a, NSError *e) { app = a; error = e; }];
        if (!waitFor(20, ^BOOL { return app || error; }) || error) {
            NSLog(@"LaunchServices error %@", error ?: @"timeout");
            return 4;
        }
        if (![app.bundleIdentifier isEqual:identity] ||
            ![app.bundleURL.URLByResolvingSymlinksInPath.path isEqual:url.URLByResolvingSymlinksInPath.path]) return 5;
        for (NSRunningApplication *old in prior) if (app.processIdentifier == old.processIdentifier) return 6;
        BOOL ready = waitFor(15, ^BOOL {
            return app.terminated || (app.finishedLaunching && [NSFileManager.defaultManager fileExistsAtPath:db]
                                      && windowFor(app.processIdentifier));
        });
        if (ready && !app.terminated) {
            puts("ready");
            fflush(stdout);
            (void)getchar(); // The Python driver closes stdin after inspecting the test library.
        }
        if (app.terminated) return 7;
        BOOL requested = [app terminate];
        if (!waitFor(12, ^BOOL { return app.terminated; })) {
            [app forceTerminate];
            return 8;
        }
        return ready && requested ? 0 : 9;
    }
}
