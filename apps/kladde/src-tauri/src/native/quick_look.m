#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>
#import <Quartz/Quartz.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

typedef void (*kladde_copy_bytes)(void *result, const uint8_t *data, size_t length);

static const int64_t THUMBNAIL_WAIT_SECONDS = 15;
static const CGFloat PANEL_WIDTH = 860;
static const CGFloat PANEL_HEIGHT = 640;

@interface KladdeQuickLookPanel : NSPanel
@end

@implementation KladdeQuickLookPanel
- (void)cancelOperation:(id)sender {
    [self close];
}
@end

@interface KladdeQuickLook : NSObject <NSWindowDelegate>
@property(strong) NSPanel *panel;
@property(strong) QLPreviewView *view;
@property(strong) NSURL *folder;
@end

static KladdeQuickLook *shown = nil;

@implementation KladdeQuickLook
- (void)windowWillClose:(NSNotification *)notification {
    [self.view close];
    [[NSFileManager defaultManager] removeItemAtURL:self.folder error:nil];
    if (shown == self) shown = nil;
}
@end

static NSData *jpeg_of(CGImageRef image) {
    if (image == NULL) return nil;
    NSMutableData *data = [NSMutableData data];
    CFStringRef type = (__bridge CFStringRef)UTTypeJPEG.identifier;
    CGImageDestinationRef destination =
        CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data, type, 1, NULL);
    if (destination == NULL) return nil;
    NSDictionary *options = @{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality : @0.8};
    CGImageDestinationAddImage(destination, image, (__bridge CFDictionaryRef)options);
    BOOL finished = CGImageDestinationFinalize(destination);
    CFRelease(destination);
    return finished ? data : nil;
}

bool kladde_quicklook_thumbnail(const char *path, size_t edge, void *result, kladde_copy_bytes copy) {
    @autoreleasepool {
        NSString *text = path ? [NSString stringWithUTF8String:path] : nil;
        if (text == nil || copy == NULL) return false;
        NSURL *url = [NSURL fileURLWithPath:text];
        QLThumbnailGenerationRequest *request = [[QLThumbnailGenerationRequest alloc]
              initWithFileAtURL:url
                           size:CGSizeMake(edge, edge)
                          scale:1
            representationTypes:QLThumbnailGenerationRequestRepresentationTypeThumbnail];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block NSData *jpeg = nil;
        [[QLThumbnailGenerator sharedGenerator]
            generateBestRepresentationForRequest:request
                               completionHandler:^(QLThumbnailRepresentation *thumbnail, NSError *__unused error) {
                                 if (thumbnail != nil) jpeg = jpeg_of(thumbnail.CGImage);
                                 dispatch_semaphore_signal(done);
                               }];
        dispatch_time_t limit = dispatch_time(DISPATCH_TIME_NOW, THUMBNAIL_WAIT_SECONDS * NSEC_PER_SEC);
        if (dispatch_semaphore_wait(done, limit) != 0) {
            [[QLThumbnailGenerator sharedGenerator] cancelRequest:request];
            return false;
        }
        if (jpeg == nil || jpeg.length == 0) return false;
        copy(result, jpeg.bytes, jpeg.length);
        return true;
    }
}

static NSPanel *preview_panel(NSString *title) {
    NSWindowStyleMask style =
        NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable;
    NSPanel *panel = [[KladdeQuickLookPanel alloc] initWithContentRect:NSMakeRect(0, 0, PANEL_WIDTH, PANEL_HEIGHT)
                                                             styleMask:style
                                                               backing:NSBackingStoreBuffered
                                                                 defer:NO];
    panel.title = title;
    panel.releasedWhenClosed = NO;
    panel.hidesOnDeactivate = NO;
    return panel;
}

bool kladde_quicklook_show(const char *path, const char *folder, const char *title) {
    NSString *file = path ? [NSString stringWithUTF8String:path] : nil;
    NSString *place = folder ? [NSString stringWithUTF8String:folder] : nil;
    NSString *name = title ? [NSString stringWithUTF8String:title] : nil;
    if (file == nil || place == nil || name == nil) return false;

    dispatch_async(dispatch_get_main_queue(), ^{
      [shown.panel close];
      NSPanel *panel = preview_panel(name);
      QLPreviewView *view = [[QLPreviewView alloc] initWithFrame:panel.contentView.bounds
                                                           style:QLPreviewViewStyleNormal];
      view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
      view.shouldCloseWithWindow = NO;
      view.previewItem = [NSURL fileURLWithPath:file];
      panel.contentView = view;
      KladdeQuickLook *controller = [KladdeQuickLook new];
      controller.panel = panel;
      controller.view = view;
      controller.folder = [NSURL fileURLWithPath:place isDirectory:YES];
      panel.delegate = controller;
      shown = controller;
      [panel center];
      [panel makeKeyAndOrderFront:nil];
    });
    return true;
}
