#import <AppKit/AppKit.h>

typedef void (*kladde_picked)(const char *json);

static void report(NSArray<NSURL *> *urls, kladde_picked done) {
    NSMutableArray<NSString *> *paths = [NSMutableArray array];
    for (NSURL *url in urls) {
        if (url.isFileURL && url.path.length) {
            [paths addObject:url.path];
        }
    }
    NSData *data = [NSJSONSerialization dataWithJSONObject:paths options:0 error:nil];
    NSString *text = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : @"[]";
    done(text.UTF8String);
}

void kladde_pick_files(bool folders, kladde_picked done) {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseFiles = !folders;
    panel.canChooseDirectories = folders;
    panel.allowsMultipleSelection = YES;
    panel.resolvesAliases = NO;
    panel.canCreateDirectories = NO;
    [NSApp activateIgnoringOtherApps:YES];
    [panel beginWithCompletionHandler:^(NSModalResponse result) {
        report(result == NSModalResponseOK ? panel.URLs : @[], done);
    }];
}
