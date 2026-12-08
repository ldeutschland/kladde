#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <PDFKit/PDFKit.h>
#import <Vision/Vision.h>
#import "pdf_editing.h"
#import <TargetConditionals.h>
#if TARGET_OS_OSX
#import <AppKit/AppKit.h>
#else
#import <UIKit/UIKit.h>
#endif

static const size_t imageEdge = 2400;
static const size_t regionEdge = 4096;
static const NSUInteger textLineLimit = 4000;
static const float smallestRegion = 0.005f;
static const float regionSlack = 0.001f;
static const size_t labelEdge = 768;
static const NSUInteger pageLimit = 200;
static const NSUInteger searchPageLimit = 5000;
static const NSStringCompareOptions findOptions = NSCaseInsensitiveSearch | NSDiacriticInsensitiveSearch;

typedef void (*PlainRelease)(uint8_t *, size_t, size_t);

@interface KladdeOpenedPdf : NSObject
@property(nonatomic, strong) NSData *data;
@property(nonatomic, strong) PDFDocument *document;
@end

@implementation KladdeOpenedPdf
@end

PDFDocument *kladde_opened_document(void *opened) {
    return opened ? ((__bridge KladdeOpenedPdf *)opened).document : nil;
}

NSData *kladde_opened_data(void *opened) {
    return opened ? ((__bridge KladdeOpenedPdf *)opened).data : nil;
}

bool kladde_opened_bytes(void *opened, const uint8_t **bytes, size_t *length) {
    NSData *data = kladde_opened_data(opened);
    if (!data) return false;
    *bytes = data.bytes;
    *length = data.length;
    return true;
}

static NSData *ownedPlain(uint8_t *bytes, size_t length, size_t capacity, PlainRelease release) {
    NSData *data = [[NSData alloc] initWithBytesNoCopy:bytes length:length deallocator:^(void *plain, NSUInteger size) {
        release(plain, size, capacity);
    }];
    if (!data) release(bytes, length, capacity);
    return data;
}

void *kladde_pdf_open(uint8_t *bytes, size_t length, size_t capacity, PlainRelease release) {
    if (!bytes || !release) return NULL;
    @autoreleasepool {
        NSData *data = ownedPlain(bytes, length, capacity, release);
        if (!data) return NULL;
        @try {
            PDFDocument *document = [[PDFDocument alloc] initWithData:data];
            if (!document || document.isLocked || !document.pageCount) return NULL;
            KladdeOpenedPdf *opened = [KladdeOpenedPdf new];
            opened.data = data;
            opened.document = document;
            return (void *)CFBridgingRetain(opened);
        } @catch (NSException *exception) {
            return NULL;
        }
    }
}

void kladde_pdf_close(void *opened) {
    if (!opened) return;
    @autoreleasepool {
        (void)CFBridgingRelease(opened);
    }
}

static int atUtilityPriority(int (^work)(void)) {
    __block int status = -1;
    dispatch_semaphore_t finished = dispatch_semaphore_create(0);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        status = work();
        dispatch_semaphore_signal(finished);
    });
    dispatch_semaphore_wait(finished, DISPATCH_TIME_FOREVER);
    return status;
}

static NSArray<VNRecognizedTextObservation *> *recognizedLines(CGImageRef image) {
    if (!image) return nil;
    VNRecognizeTextRequest *request = [VNRecognizeTextRequest new];
    request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    request.automaticallyDetectsLanguage = YES;
    request.recognitionLanguages = @[@"de-DE", @"en-US"];
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
    if (![handler performRequests:@[request] error:nil]) return nil;
    return request.results;
}

static BOOL recognize(CGImageRef image, NSMutableString *output, NSString *embedded) {
    NSArray<VNRecognizedTextObservation *> *lines = recognizedLines(image);
    if (!lines) return NO;
    for (VNRecognizedTextObservation *line in lines) {
        NSString *text = [line topCandidates:1].firstObject.string;
        if (text.length && (!embedded.length || ![embedded containsString:text])) {
            [output appendFormat:@"%@\n", [text stringByReplacingOccurrencesOfString:@"\f" withString:@" "]];
        }
    }
    return YES;
}

static CGImageRef renderPage(PDFPage *documentPage, BOOL inColor, size_t edge) {
    CGSize shown = kladde_shown_size(documentPage);
    if (!isfinite(shown.width) || !isfinite(shown.height) || shown.width <= 0 || shown.height <= 0) return NULL;
    CGFloat scale = edge / MAX(shown.width, shown.height);
    size_t width = MAX(1, round(shown.width * scale));
    size_t height = MAX(1, round(shown.height * scale));
    CGColorSpaceRef color = inColor ? CGColorSpaceCreateDeviceRGB() : CGColorSpaceCreateDeviceGray();
    CGContextRef context = CGBitmapContextCreate(NULL, width, height, 8, 0, color, inColor ? kCGImageAlphaNoneSkipLast : kCGImageAlphaNone);
    CGColorSpaceRelease(color);
    if (!context) return NULL;
    CGContextSetGrayFillColor(context, 1, 1);
    CGContextFillRect(context, CGRectMake(0, 0, width, height));
    CGContextScaleCTM(context, scale, scale);
    [documentPage drawWithBox:kPDFDisplayBoxCropBox toContext:context];
    CGImageRef image = CGBitmapContextCreateImage(context);
    CGContextRelease(context);
    return image;
}

typedef struct {
    float *boxes;
    uint32_t *places;
    size_t capacity;
    size_t count;
    uint32_t matches;
    uint32_t page;
} Found;

static BOOL isFull(const Found *into) {
    return into->count >= into->capacity;
}

static void addBox(CGRect found, CGSize whole, Found *into) {
    if (isFull(into) || whole.width <= 0 || whole.height <= 0) return;
    float *box = into->boxes + into->count * 4;
    box[0] = CGRectGetMinX(found) / whole.width;
    box[1] = 1 - CGRectGetMaxY(found) / whole.height;
    box[2] = CGRectGetWidth(found) / whole.width;
    box[3] = CGRectGetHeight(found) / whole.height;
    if (into->places) {
        into->places[into->count * 2] = into->page;
        into->places[into->count * 2 + 1] = into->matches;
    }
    into->count += 1;
}

static void textBoxes(PDFPage *page, NSString *term, Found *into) {
    CGSize shown = kladde_shown_size(page);
    CGAffineTransform toShown = [page transformForBox:kPDFDisplayBoxCropBox];
    NSString *text = page.string;
    NSRange remaining = NSMakeRange(0, text.length);
    while (!isFull(into) && remaining.length) {
        NSRange match = [text rangeOfString:term options:findOptions range:remaining];
        if (match.location == NSNotFound) break;
        for (PDFSelection *line in [page selectionForRange:match].selectionsByLine) {
            addBox(CGRectApplyAffineTransform([line boundsForPage:page], toShown), shown, into);
        }
        into->matches += 1;
        remaining = NSMakeRange(NSMaxRange(match), text.length - NSMaxRange(match));
    }
}

static void recognizedBoxes(CGImageRef image, NSString *term, Found *into) {
    for (VNRecognizedTextObservation *line in recognizedLines(image)) {
        VNRecognizedText *candidate = [line topCandidates:1].firstObject;
        NSString *text = candidate.string;
        NSRange remaining = NSMakeRange(0, text.length);
        while (!isFull(into) && remaining.length) {
            NSRange match = [text rangeOfString:term options:findOptions range:remaining];
            if (match.location == NSNotFound) break;
            VNRectangleObservation *box = [candidate boundingBoxForRange:match error:nil];
            if (box) addBox(box.boundingBox, CGSizeMake(1, 1), into);
            into->matches += 1;
            remaining = NSMakeRange(NSMaxRange(match), text.length - NSMaxRange(match));
        }
    }
}

static BOOL pageHasImages(CGPDFPageRef page) {
    CGPDFDictionaryRef node = CGPDFPageGetDictionary(page);
    CGPDFDictionaryRef resources = NULL;
    for (int depth = 0; node && depth < 32; depth++) {
        if (CGPDFDictionaryGetDictionary(node, "Resources", &resources)) break;
        if (!CGPDFDictionaryGetDictionary(node, "Parent", &node)) break;
    }
    CGPDFDictionaryRef objects = NULL;
    return resources && CGPDFDictionaryGetDictionary(resources, "XObject", &objects) && CGPDFDictionaryGetCount(objects) > 0;
}

static int extractPDF(NSData *data, NSMutableString *output, size_t capacity) {
    PDFDocument *pdf = [[PDFDocument alloc] initWithData:data];
    if (!pdf || pdf.isLocked || !pdf.allowsCopying || !pdf.pageCount) return -1;
    BOOL partial = pdf.pageCount > pageLimit;
    for (NSUInteger i = 0; i < MIN(pdf.pageCount, pageLimit); i++) {
        @autoreleasepool {
            PDFPage *page = [pdf pageAtIndex:i];
            NSString *text = [page.string stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
            if (i) [output appendString:@"\f"];
            if (text.length) [output appendFormat:@"%@\n",  [text stringByReplacingOccurrencesOfString:@"\f" withString:@" "]];
            if (output.length >= capacity) return 1;
            CGPDFPageRef pdfPage = page.pageRef;
            if (!pdfPage) {
                partial = YES;
            } else if (text.length < 32 || pageHasImages(pdfPage)) {
                CGImageRef image = renderPage(page, NO, imageEdge);
                if (!recognize(image, output, text)) partial = YES;
                if (image) CGImageRelease(image);
            }
            if (output.length >= capacity) return 1;
        }
    }
    return partial ? 1 : 0;
}

static CGImageRef imageThumbnail(CGImageSourceRef source, size_t index, size_t edge) {
    NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, index, NULL));
    double width = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] doubleValue];
    double height = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] doubleValue];
    if (width < 1 || height < 1 || width * height > 100000000) return NULL;
    NSDictionary *options = @{(__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
                              (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
                              (__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize: @(edge)};
    return CGImageSourceCreateThumbnailAtIndex(source, index, (__bridge CFDictionaryRef)options);
}

static NSArray<NSString *> *previewTypes(void) {
    return @[@"public.png", @"public.jpeg", @"public.tiff", @"public.heic", @"public.heif",
             @"public.avif", @"org.webmproject.webp", @"com.compuserve.gif", @"com.microsoft.bmp", @"public.jpeg-2000"];
}

static BOOL isPreviewImage(CGImageSourceRef source) {
    NSString *type = (__bridge NSString *)CGImageSourceGetType(source);
    return type && [previewTypes() containsObject:type];
}

void kladde_restrict_image_types(void) {
    CGImageSourceSetAllowableTypes((__bridge CFArrayRef)previewTypes());
}

static int extractImage(NSData *data, NSMutableString *output, size_t capacity) {
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    if (!source) return -2;
    if (!isPreviewImage(source)) {
        CFRelease(source);
        return -2;
    }
    NSString *type = (__bridge NSString *)CGImageSourceGetType(source);
    size_t count = CGImageSourceGetCount(source);
    size_t pages = [type isEqual:@"public.tiff"] ? count : MIN(count, 1);
    BOOL partial = pages > pageLimit;
    for (size_t i = 0; i < MIN(pages, pageLimit); i++) {
        @autoreleasepool {
            if (i) [output appendString:@"\f"];
            CGImageRef image = imageThumbnail(source, i, imageEdge);
            if (!recognize(image, output, nil)) partial = YES;
            if (image) CGImageRelease(image);
            if (output.length >= capacity) {
                partial = YES;
                break;
            }
        }
    }
    CFRelease(source);
    if (!pages || (partial && !output.length)) return -1;
    return partial ? 1 : 0;
}

int kladde_recognize(const uint8_t *bytes, size_t length, bool pdf, uint8_t *buffer, size_t capacity, size_t *written) {
    return atUtilityPriority(^int {
        @autoreleasepool {
            @try {
                NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
                NSMutableString *output = [NSMutableString new];
                int status = pdf ? extractPDF(data, output, capacity) : extractImage(data, output, capacity);
                if (status < 0) return status;
                NSRange rest;
                [output getBytes:buffer maxLength:capacity usedLength:written encoding:NSUTF8StringEncoding
                         options:0 range:NSMakeRange(0, output.length) remainingRange:&rest];
                return rest.length ? 1 : status;
            } @catch (NSException *exception) {
                return -1;
            }
        }
    });
}

static NSString *rankedLabels(CGImageRef image, float minimum, size_t limit) {
    VNClassifyImageRequest *request = [VNClassifyImageRequest new];
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
    if (![handler performRequests:@[request] error:nil]) return nil;
    NSSortDescriptor *byConfidence = [NSSortDescriptor sortDescriptorWithKey:@"confidence" ascending:NO];
    NSArray<VNClassificationObservation *> *ranked = [request.results sortedArrayUsingDescriptors:@[byConfidence]];
    NSMutableString *labels = [NSMutableString new];
    size_t count = 0;
    for (VNClassificationObservation *observation in ranked) {
        if (observation.confidence < minimum || count == limit) break;
        [labels appendFormat:@"%@\n", observation.identifier];
        count++;
    }
    return labels;
}

size_t kladde_image_labels(const uint8_t *bytes, size_t length, float minimum, size_t limit, uint8_t *buffer,
                           size_t capacity) {
    if (capacity > INT_MAX) return 0;
    return (size_t)MAX(0, atUtilityPriority(^int {
        @autoreleasepool {
            @try {
                NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
                CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
                if (!source) return 0;
                CGImageRef image = isPreviewImage(source) ? imageThumbnail(source, 0, labelEdge) : NULL;
                CFRelease(source);
                if (!image) return 0;
                NSString *labels = rankedLabels(image, minimum, limit);
                CGImageRelease(image);
                NSUInteger written = 0;
                [labels getBytes:buffer maxLength:capacity usedLength:&written encoding:NSUTF8StringEncoding
                         options:0 range:NSMakeRange(0, labels.length) remainingRange:NULL];
                return (int)written;
            } @catch (NSException *exception) {
                return 0;
            }
        }
    }));
}

static void sendJpeg(CGImageRef image, void *result, void (*copy)(void *, const uint8_t *, size_t)) {
    NSMutableData *jpeg = [NSMutableData data];
    CGImageDestinationRef dest = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)jpeg, CFSTR("public.jpeg"), 1, NULL);
    if (!dest) return;
    NSDictionary *quality = @{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality: @0.92};
    CGImageDestinationAddImage(dest, image, (__bridge CFDictionaryRef)quality);
    BOOL ready = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    if (ready) copy(result, jpeg.bytes, jpeg.length);
}

static CGImageRef pdfPageImage(PDFDocument *document, size_t index, size_t edge) {
    if (!document || document.isLocked || index >= document.pageCount) return NULL;
    PDFPage *page = [document pageAtIndex:index];
    return page.pageRef ? renderPage(page, YES, edge) : NULL;
}

size_t kladde_file_preview(const uint8_t *bytes, size_t length, size_t index, bool pdf, size_t edge, void *result,
                           void (*copy)(void *, const uint8_t *, size_t)) {
    if (!edge || edge > imageEdge) return 0;
    @autoreleasepool {
        @try {
            NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
            CGImageRef image = NULL;
            size_t count;
            if (pdf) {
                PDFDocument *document = [[PDFDocument alloc] initWithData:data];
                count = document.pageCount;
                image = pdfPageImage(document, index, edge);
            } else {
                CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
                if (!source) return 0;
                count = isPreviewImage(source) ? CGImageSourceGetCount(source) : 0;
                if (index < count) image = imageThumbnail(source, index, edge);
                CFRelease(source);
            }
            if (!image) return 0;
            sendJpeg(image, result, copy);
            CGImageRelease(image);
            return count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

size_t kladde_pdf_preview(void *opened, size_t index, size_t edge, void *result,
                          void (*copy)(void *, const uint8_t *, size_t)) {
    if (!edge || edge > imageEdge) return 0;
    @autoreleasepool {
        @try {
            PDFDocument *document = kladde_opened_document(opened);
            CGImageRef image = pdfPageImage(document, index, edge);
            if (!image) return 0;
            sendJpeg(image, result, copy);
            CGImageRelease(image);
            return document.pageCount;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

static BOOL validRegion(const float *region) {
    for (size_t i = 0; i < 4; i++) {
        if (!isfinite(region[i])) return NO;
    }
    return region[0] >= 0 && region[1] >= 0 && region[2] >= smallestRegion && region[3] >= smallestRegion &&
           region[0] + region[2] <= 1 + regionSlack && region[1] + region[3] <= 1 + regionSlack;
}

static CGImageRef renderRegion(PDFPage *page, CGRect region, size_t edge) {
    CGSize shown = kladde_shown_size(page);
    if (!isfinite(shown.width) || !isfinite(shown.height) || shown.width <= 0 || shown.height <= 0) return NULL;
    CGFloat regionWidth = region.size.width * shown.width;
    CGFloat regionHeight = region.size.height * shown.height;
    CGFloat scale = edge / MAX(regionWidth, regionHeight);
    size_t width = MAX(1, round(regionWidth * scale));
    size_t height = MAX(1, round(regionHeight * scale));
    CGColorSpaceRef color = CGColorSpaceCreateDeviceRGB();
    CGContextRef context =
        CGBitmapContextCreate(NULL, width, height, 8, 0, color, (CGBitmapInfo)kCGImageAlphaNoneSkipLast);
    CGColorSpaceRelease(color);
    if (!context) return NULL;
    CGContextSetGrayFillColor(context, 1, 1);
    CGContextFillRect(context, CGRectMake(0, 0, width, height));
    CGContextScaleCTM(context, scale, scale);
    CGContextTranslateCTM(context, -region.origin.x * shown.width,
                          -(1 - region.origin.y - region.size.height) * shown.height);
    [page drawWithBox:kPDFDisplayBoxCropBox toContext:context];
    CGImageRef image = CGBitmapContextCreateImage(context);
    CGContextRelease(context);
    return image;
}

size_t kladde_pdf_region(void *opened, size_t index, const float *region, size_t edge, void *result,
                         void (*copy)(void *, const uint8_t *, size_t)) {
    if (!edge || edge > regionEdge || !region || !validRegion(region)) return 0;
    @autoreleasepool {
        @try {
            PDFDocument *document = kladde_opened_document(opened);
            if (!document || document.isLocked || index >= document.pageCount) return 0;
            PDFPage *page = [document pageAtIndex:index];
            if (!page.pageRef) return 0;
            CGImageRef image = renderRegion(page, CGRectMake(region[0], region[1], region[2], region[3]), edge);
            if (!image) return 0;
            sendJpeg(image, result, copy);
            CGImageRelease(image);
            return document.pageCount;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

static NSArray<NSNumber *> *topLeftBox(CGRect found, CGSize whole) {
    return @[
        @(CGRectGetMinX(found) / whole.width), @(1 - CGRectGetMaxY(found) / whole.height),
        @(CGRectGetWidth(found) / whole.width), @(CGRectGetHeight(found) / whole.height)
    ];
}

static NSArray<NSDictionary *> *embeddedLines(PDFPage *page) {
    CGRect crop = [page boundsForBox:kPDFDisplayBoxCropBox];
    if (!page.string.length || crop.size.width <= 0 || crop.size.height <= 0) return nil;
    PDFSelection *all = [page selectionForRect:[page boundsForBox:kPDFDisplayBoxMediaBox]];
    NSMutableArray<NSDictionary *> *lines = [NSMutableArray array];
    for (PDFSelection *line in all.selectionsByLine) {
        NSString *text = line.string;
        if (!text.length) continue;
        CGRect box = CGRectOffset([line boundsForPage:page], -crop.origin.x, -crop.origin.y);
        [lines addObject:@{@"t" : text, @"b" : topLeftBox(box, crop.size)}];
        if (lines.count >= textLineLimit) break;
    }
    return lines;
}

static NSArray<NSDictionary *> *recognizedTextLines(CGImageRef image) {
    NSArray<VNRecognizedTextObservation *> *found = recognizedLines(image);
    if (!found) return nil;
    NSMutableArray<NSDictionary *> *lines = [NSMutableArray array];
    for (VNRecognizedTextObservation *line in found) {
        NSString *text = [line topCandidates:1].firstObject.string;
        if (!text.length) continue;
        CGRect box = line.boundingBox;
        NSArray *corner = @[
            @(box.origin.x), @(1 - box.origin.y - box.size.height), @(box.size.width), @(box.size.height)
        ];
        [lines addObject:@{@"t" : text, @"b" : corner}];
        if (lines.count >= textLineLimit) break;
    }
    return lines;
}

static BOOL sendLines(NSArray *lines, NSInteger rotation, void *result, void (*copy)(void *, const uint8_t *, size_t)) {
    NSDictionary *page = @{@"r" : @(((rotation % 360) + 360) % 360), @"l" : lines};
    NSData *json = [NSJSONSerialization dataWithJSONObject:page options:0 error:nil];
    if (!json) return NO;
    copy(result, json.bytes, json.length);
    return YES;
}

int kladde_pdf_text_lines(void *opened, size_t index, void *result, void (*copy)(void *, const uint8_t *, size_t),
                          void **image) {
    @autoreleasepool {
        @try {
            PDFDocument *document = kladde_opened_document(opened);
            if (!document || document.isLocked || index >= document.pageCount || !image) return 0;
            PDFPage *page = [document pageAtIndex:index];
            NSArray *lines = embeddedLines(page);
            if (lines.count) return sendLines(lines, page.rotation, result, copy) ? 1 : 0;
            if (!page.pageRef) return 0;
            *image = (void *)renderPage(page, NO, imageEdge);
            return *image ? 2 : 0;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

int kladde_recognized_text_lines(void *image, void *result, void (*copy)(void *, const uint8_t *, size_t)) {
    if (!image) return 0;
    @autoreleasepool {
        @try {
            NSArray *lines = recognizedTextLines((CGImageRef)image);
            return lines && sendLines(lines, 0, result, copy) ? 1 : 0;
        } @catch (NSException *exception) {
            return 0;
        } @finally {
            CGImageRelease((CGImageRef)image);
        }
    }
}

static void pdfBoxes(PDFDocument *document, size_t index, NSString *wanted, Found *into) {
    if (!document || document.isLocked || index >= document.pageCount) return;
    PDFPage *page = [document pageAtIndex:index];
    textBoxes(page, wanted, into);
    if (into->count || !page.pageRef) return;
    CGImageRef image = renderPage(page, NO, imageEdge);
    recognizedBoxes(image, wanted, into);
    if (image) CGImageRelease(image);
}

size_t kladde_find_boxes(const uint8_t *bytes, size_t length, size_t index, bool pdf, const char *term, float *boxes,
                         size_t capacity) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity) return 0;
            NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
            Found into = {boxes, NULL, capacity, 0, 0, 0};
            if (pdf) {
                pdfBoxes([[PDFDocument alloc] initWithData:data], index, wanted, &into);
                return into.count;
            }
            CGImageRef image = NULL;
            CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
            if (!source) return 0;
            if (isPreviewImage(source) && index < CGImageSourceGetCount(source)) image = imageThumbnail(source, index, imageEdge);
            CFRelease(source);
            recognizedBoxes(image, wanted, &into);
            if (image) CGImageRelease(image);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

size_t kladde_pdf_find_boxes(void *opened, size_t index, const char *term, float *boxes, size_t capacity) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity) return 0;
            Found into = {boxes, NULL, capacity, 0, 0, 0};
            pdfBoxes(kladde_opened_document(opened), index, wanted, &into);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

static BOOL mentions(NSString *text, NSString *term) {
    return text && [text rangeOfString:term options:findOptions].location != NSNotFound;
}

static NSArray<NSString *> *indexedPages(const uint8_t *known, size_t length, size_t pages) {
    if (!pages) return @[];
    NSString *text = known && length ? [[NSString alloc] initWithBytes:known length:length encoding:NSUTF8StringEncoding] : @"";
    NSArray<NSString *> *segments = [text componentsSeparatedByString:@"\f"];
    if (!segments) return @[];
    return [segments subarrayWithRange:NSMakeRange(0, MIN(pages, segments.count))];
}

static void markPage(Found *into) {
    addBox(CGRectZero, CGSizeMake(1, 1), into);
    into->matches += 1;
}

static void recognizedPage(PDFPage *page, NSString *term, Found *into) {
    if (!page.pageRef) return;
    CGImageRef image = renderPage(page, NO, imageEdge);
    recognizedBoxes(image, term, into);
    if (image) CGImageRelease(image);
}

static void findInDocument(PDFDocument *document, NSString *term, NSArray<NSString *> *indexed, Found *into) {
    if (!document || document.isLocked) return;
    NSUInteger pages = MIN(document.pageCount, searchPageLimit);
    for (NSUInteger index = 0; index < pages && !isFull(into); index++) {
        @autoreleasepool {
            BOOL known = index < indexed.count;
            if (known && !mentions(indexed[index], term)) continue;
            uint32_t before = into->matches;
            PDFPage *page = [document pageAtIndex:index];
            into->page = (uint32_t)index;
            textBoxes(page, term, into);
            if (into->matches > before || !known) continue;
            recognizedPage(page, term, into);
            if (into->matches == before) markPage(into);
        }
    }
}

static void findInImage(NSData *data, NSString *term, NSArray<NSString *> *indexed, Found *into) {
    BOOL known = indexed.count > 0;
    if (known && !mentions(indexed[0], term)) return;
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    if (!source) return;
    BOOL readable = isPreviewImage(source) && CGImageSourceGetCount(source) > 0;
    CGImageRef image = readable ? imageThumbnail(source, 0, imageEdge) : NULL;
    CFRelease(source);
    recognizedBoxes(image, term, into);
    if (image) CGImageRelease(image);
    if (known && !into->matches) markPage(into);
}

size_t kladde_find_all(const uint8_t *bytes, size_t length, bool pdf, const char *term, const uint8_t *known,
                       size_t knownLength, size_t knownPages, uint32_t *places, float *boxes, size_t capacity) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity) return 0;
            NSArray<NSString *> *indexed = indexedPages(known, knownLength, knownPages);
            NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
            Found into = {boxes, places, capacity, 0, 0, 0};
            if (pdf) findInDocument([[PDFDocument alloc] initWithData:data], wanted, indexed, &into);
            else findInImage(data, wanted, indexed, &into);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

size_t kladde_pdf_find_all(void *opened, const char *term, const uint8_t *known, size_t knownLength, size_t knownPages,
                           uint32_t *places, float *boxes, size_t capacity) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity) return 0;
            NSArray<NSString *> *indexed = indexedPages(known, knownLength, knownPages);
            Found into = {boxes, places, capacity, 0, 0, 0};
            findInDocument(kladde_opened_document(opened), wanted, indexed, &into);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

void kladde_open_source(const char *address) {
    NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:address]];
    if (!url) return;
    dispatch_async(dispatch_get_main_queue(), ^{
#if TARGET_OS_OSX
        [[NSWorkspace sharedWorkspace] openURL:url];
#else
        [[UIApplication sharedApplication] openURL:url options:@{} completionHandler:nil];
#endif
    });
}
