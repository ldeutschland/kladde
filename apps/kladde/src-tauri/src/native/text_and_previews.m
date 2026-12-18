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
static const NSUInteger recognizedPageLimit = 24;
static const NSUInteger copiedByteLimit = 48 * 1024 * 1024;
static const NSUInteger copiedStreamLimit = 2000;
static const int copiedDepthLimit = 40;
static const size_t firstCopiedStream = 4;
static const NSStringCompareOptions findOptions = NSCaseInsensitiveSearch | NSDiacriticInsensitiveSearch;

typedef void (*PlainRelease)(uint8_t *, size_t, size_t);
typedef size_t (*StreamRead)(void *, void *, off_t, size_t);
typedef void (*StreamRelease)(void *);
typedef void (^PageDrawing)(CGContextRef context);

@interface KladdeOpenedPdf : NSObject
@property(nonatomic, strong) NSData *data;
@property(nonatomic, strong) PDFDocument *document;
@property(nonatomic, assign) CGPDFDocumentRef streamed;
@property(nonatomic, strong) NSCache<NSNumber *, NSArray<VNRecognizedTextObservation *> *> *recognized;
@end

@implementation KladdeOpenedPdf
- (instancetype)init {
    self = [super init];
    if (!self) return nil;
    _recognized = [NSCache new];
    _recognized.countLimit = recognizedPageLimit;
    return self;
}

- (void)dealloc {
    CGPDFDocumentRelease(_streamed);
}
@end

static NSArray<VNRecognizedTextObservation *> *knownLines(void *opened, size_t index) {
    return opened ? [((__bridge KladdeOpenedPdf *)opened).recognized objectForKey:@(index)] : nil;
}

PDFDocument *kladde_opened_document(void *opened) {
    return opened ? ((__bridge KladdeOpenedPdf *)opened).document : nil;
}

NSData *kladde_opened_data(void *opened) {
    return opened ? ((__bridge KladdeOpenedPdf *)opened).data : nil;
}

CGPDFDocumentRef kladde_opened_streamed(void *opened) {
    return opened ? ((__bridge KladdeOpenedPdf *)opened).streamed : NULL;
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

static CGPDFDocumentRef streamedDocument(void *info, size_t size, StreamRead read, StreamRelease release) {
    CGDataProviderDirectCallbacks callbacks = {0, NULL, NULL, read, release};
    CGDataProviderRef provider = CGDataProviderCreateDirect(info, (off_t)size, &callbacks);
    if (!provider) {
        release(info);
        return NULL;
    }
    CGPDFDocumentRef document = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    if (document && CGPDFDocumentIsUnlocked(document) && CGPDFDocumentGetNumberOfPages(document)) return document;
    CGPDFDocumentRelease(document);
    return NULL;
}

void *kladde_pdf_open_streamed(void *info, size_t size, StreamRead read, StreamRelease release) {
    if (!info || !read || !release) return NULL;
    @autoreleasepool {
        CGPDFDocumentRef document = streamedDocument(info, size, read, release);
        if (!document) return NULL;
        KladdeOpenedPdf *opened = [KladdeOpenedPdf new];
        opened.streamed = document;
        return (void *)CFBridgingRetain(opened);
    }
}

void kladde_pdf_close(void *opened) {
    if (!opened) return;
    @autoreleasepool {
        (void)CFBridgingRelease(opened);
    }
}

static qos_class_t workPriority(void) {
#if TARGET_OS_OSX
    return QOS_CLASS_USER_INITIATED;
#else
    return QOS_CLASS_UTILITY;
#endif
}

static int atWorkPriority(int (^work)(void)) {
    __block int status = -1;
    dispatch_semaphore_t finished = dispatch_semaphore_create(0);
    dispatch_async(dispatch_get_global_queue(workPriority(), 0), ^{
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

static NSArray<VNRecognizedTextObservation *> *pageLines(void *opened, size_t index, CGImageRef image) {
    NSArray<VNRecognizedTextObservation *> *lines = recognizedLines(image);
    if (lines && opened) [((__bridge KladdeOpenedPdf *)opened).recognized setObject:lines forKey:@(index)];
    return lines;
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

static int quarterTurns(CGPDFPageRef page) {
    int angle = ((CGPDFPageGetRotationAngle(page) % 360) + 360) % 360;
    return angle % 90 ? 0 : angle;
}

CGSize kladde_streamed_size(CGPDFPageRef page) {
    if (!page) return CGSizeZero;
    CGRect crop = CGPDFPageGetBoxRect(page, kCGPDFCropBox);
    int turns = quarterTurns(page);
    return turns == 90 || turns == 270 ? CGSizeMake(crop.size.height, crop.size.width) : crop.size;
}

static CGAffineTransform streamedToShown(CGPDFPageRef page) {
    CGRect crop = CGPDFPageGetBoxRect(page, kCGPDFCropBox);
    CGFloat left = CGRectGetMinX(crop), bottom = CGRectGetMinY(crop);
    CGFloat right = CGRectGetMaxX(crop), top = CGRectGetMaxY(crop);
    switch (quarterTurns(page)) {
        case 90: return CGAffineTransformMake(0, -1, 1, 0, -bottom, right);
        case 180: return CGAffineTransformMake(-1, 0, 0, -1, right, top);
        case 270: return CGAffineTransformMake(0, 1, -1, 0, top, -left);
        default: return CGAffineTransformMake(1, 0, 0, 1, -left, -bottom);
    }
}

static PageDrawing streamedDrawing(CGPDFPageRef page) {
    return ^(CGContextRef context) {
        CGContextConcatCTM(context, streamedToShown(page));
        CGContextClipToRect(context, CGPDFPageGetBoxRect(page, kCGPDFCropBox));
        CGContextDrawPDFPage(context, page);
    };
}

static PageDrawing kitDrawing(PDFPage *page) {
    return ^(CGContextRef context) {
        [page drawWithBox:kPDFDisplayBoxCropBox toContext:context];
    };
}

static BOOL drawable(CGSize shown) {
    return isfinite(shown.width) && isfinite(shown.height) && shown.width > 0 && shown.height > 0;
}

static CGImageRef renderDrawing(CGSize shown, PageDrawing draw, BOOL inColor, size_t edge) {
    if (!drawable(shown)) return NULL;
    CGFloat scale = edge / MAX(shown.width, shown.height);
    size_t width = MAX(1, round(shown.width * scale));
    size_t height = MAX(1, round(shown.height * scale));
    CGColorSpaceRef color = inColor ? CGColorSpaceCreateDeviceRGB() : CGColorSpaceCreateDeviceGray();
    CGBitmapInfo layout = (CGBitmapInfo)(inColor ? kCGImageAlphaNoneSkipLast : kCGImageAlphaNone);
    CGContextRef context = CGBitmapContextCreate(NULL, width, height, 8, 0, color, layout);
    CGColorSpaceRelease(color);
    if (!context) return NULL;
    CGContextSetGrayFillColor(context, 1, 1);
    CGContextFillRect(context, CGRectMake(0, 0, width, height));
    CGContextScaleCTM(context, scale, scale);
    draw(context);
    CGImageRef image = CGBitmapContextCreateImage(context);
    CGContextRelease(context);
    return image;
}

static CGImageRef renderPage(PDFPage *documentPage, BOOL inColor, size_t edge) {
    return renderDrawing(kladde_shown_size(documentPage), kitDrawing(documentPage), inColor, edge);
}

static CGImageRef renderStreamed(CGPDFPageRef page, BOOL inColor, size_t edge) {
    return page ? renderDrawing(kladde_streamed_size(page), streamedDrawing(page), inColor, edge) : NULL;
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

static void boxesInLines(NSArray<VNRecognizedTextObservation *> *lines, NSString *term, Found *into) {
    for (VNRecognizedTextObservation *line in lines) {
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

static void recognizedBoxes(CGImageRef image, NSString *term, Found *into) {
    boxesInLines(recognizedLines(image), term, into);
}

static CGPDFDictionaryRef pageResources(CGPDFPageRef page) {
    CGPDFDictionaryRef node = page ? CGPDFPageGetDictionary(page) : NULL;
    CGPDFDictionaryRef resources = NULL;
    for (int depth = 0; node && depth < 32; depth++) {
        if (CGPDFDictionaryGetDictionary(node, "Resources", &resources)) return resources;
        if (!CGPDFDictionaryGetDictionary(node, "Parent", &node)) break;
    }
    return NULL;
}

static BOOL pageHasImages(CGPDFPageRef page) {
    CGPDFDictionaryRef resources = pageResources(page);
    CGPDFDictionaryRef objects = NULL;
    return resources && CGPDFDictionaryGetDictionary(resources, "XObject", &objects) && CGPDFDictionaryGetCount(objects) > 0;
}

static BOOL isForm(CGPDFObjectRef object) {
    CGPDFStreamRef stream = NULL;
    const char *subtype = NULL;
    if (!CGPDFObjectGetValue(object, kCGPDFObjectTypeStream, &stream)) return NO;
    CGPDFDictionaryRef dictionary = CGPDFStreamGetDictionary(stream);
    return dictionary && CGPDFDictionaryGetName(dictionary, "Subtype", &subtype) && strcmp(subtype, "Form") == 0;
}

static BOOL holdsForms(CGPDFDictionaryRef resources) {
    CGPDFDictionaryRef objects = NULL;
    if (!CGPDFDictionaryGetDictionary(resources, "XObject", &objects)) return NO;
    __block BOOL found = NO;
    CGPDFDictionaryApplyBlock(objects, ^bool(__unused const char *key, CGPDFObjectRef value, __unused void *info) {
        found = isForm(value);
        return !found;
    }, NULL);
    return found;
}

static BOOL pageMayHaveText(CGPDFPageRef page) {
    CGPDFDictionaryRef resources = pageResources(page);
    CGPDFDictionaryRef fonts = NULL;
    if (!resources) return NO;
    if (CGPDFDictionaryGetDictionary(resources, "Font", &fonts) && CGPDFDictionaryGetCount(fonts) > 0) return YES;
    return holdsForms(resources);
}

typedef struct {
    __unsafe_unretained NSMutableData *out;
    __unsafe_unretained NSMutableArray<NSValue *> *streams;
    __unsafe_unretained NSMutableDictionary<NSValue *, NSNumber *> *numbers;
    BOOL failed;
} PageCopy;

static void putBytes(PageCopy *copy, const void *bytes, NSUInteger length) {
    if (copy->failed || copy->out.length + length > copiedByteLimit) {
        copy->failed = YES;
        return;
    }
    [copy->out appendBytes:bytes length:length];
}

static void put(PageCopy *copy, NSString *text) {
    NSData *encoded = [text dataUsingEncoding:NSASCIIStringEncoding allowLossyConversion:YES];
    putBytes(copy, encoded.bytes, encoded.length);
}

static void putName(PageCopy *copy, const char *name) {
    NSMutableString *escaped = [NSMutableString stringWithString:@"/"];
    for (const unsigned char *byte = (const unsigned char *)name; *byte; byte++) {
        BOOL plain = *byte > 32 && *byte < 127 && !strchr("#()<>[]{}/%", *byte);
        [escaped appendFormat:plain ? @"%c" : @"#%02X", *byte];
    }
    put(copy, escaped);
}

static void putString(PageCopy *copy, CGPDFStringRef string) {
    const unsigned char *bytes = CGPDFStringGetBytePtr(string);
    size_t length = CGPDFStringGetLength(string);
    NSMutableString *hex = [NSMutableString stringWithCapacity:length * 2 + 2];
    [hex appendString:@"<"];
    for (size_t i = 0; bytes && i < length; i++) [hex appendFormat:@"%02X", bytes[i]];
    [hex appendString:@">"];
    put(copy, hex);
}

static void putNumber(PageCopy *copy, CGFloat number) {
    put(copy, [NSString stringWithFormat:@"%.6f", isfinite(number) ? number : 0]);
}

static void putReference(PageCopy *copy, CGPDFStreamRef stream) {
    NSValue *key = [NSValue valueWithPointer:stream];
    NSNumber *number = copy->numbers[key];
    if (!number) {
        if (copy->streams.count >= copiedStreamLimit) {
            copy->failed = YES;
            return;
        }
        number = @(firstCopiedStream + copy->streams.count);
        copy->numbers[key] = number;
        [copy->streams addObject:key];
    }
    put(copy, [NSString stringWithFormat:@"%@ 0 R", number]);
}

static BOOL isCopiedKey(const char *key, BOOL ofStream) {
    static const char *const dropped[] = {"Parent", "Metadata", "PieceInfo", "Thumb", "StructParent", "StructParents"};
    static const char *const encoded[] = {"Length", "Filter", "DecodeParms", "F", "FFilter", "FDecodeParms", "DL"};
    for (size_t i = 0; i < sizeof(dropped) / sizeof(*dropped); i++)
        if (!strcmp(key, dropped[i])) return NO;
    for (size_t i = 0; ofStream && i < sizeof(encoded) / sizeof(*encoded); i++)
        if (!strcmp(key, encoded[i])) return NO;
    return YES;
}

static void putObject(PageCopy *copy, CGPDFObjectRef object, int depth);

static void putEntries(PageCopy *copy, CGPDFDictionaryRef dictionary, BOOL ofStream, int depth) {
    CGPDFDictionaryApplyBlock(dictionary, ^bool(const char *key, CGPDFObjectRef value, __unused void *info) {
        if (!isCopiedKey(key, ofStream)) return true;
        putName(copy, key);
        put(copy, @" ");
        putObject(copy, value, depth + 1);
        put(copy, @" ");
        return !copy->failed;
    }, NULL);
}

static void putArray(PageCopy *copy, CGPDFArrayRef array, int depth) {
    put(copy, @"[");
    for (size_t i = 0; i < CGPDFArrayGetCount(array) && !copy->failed; i++) {
        CGPDFObjectRef item = NULL;
        if (CGPDFArrayGetObject(array, i, &item)) putObject(copy, item, depth + 1);
        else put(copy, @"null");
        put(copy, @" ");
    }
    put(copy, @"]");
}

static void putScalar(PageCopy *copy, CGPDFObjectRef object) {
    CGPDFBoolean truth = 0;
    CGPDFInteger integer = 0;
    CGPDFReal real = 0;
    const char *name = NULL;
    CGPDFStringRef string = NULL;
    CGPDFObjectType type = CGPDFObjectGetType(object);
    if (type == kCGPDFObjectTypeString && CGPDFObjectGetValue(object, type, &string)) putString(copy, string);
    else if (type == kCGPDFObjectTypeName && CGPDFObjectGetValue(object, type, &name)) putName(copy, name);
    else if (type == kCGPDFObjectTypeInteger && CGPDFObjectGetValue(object, type, &integer))
        put(copy, [NSString stringWithFormat:@"%ld", (long)integer]);
    else if (type == kCGPDFObjectTypeReal && CGPDFObjectGetValue(object, type, &real)) putNumber(copy, real);
    else if (type == kCGPDFObjectTypeBoolean && CGPDFObjectGetValue(object, type, &truth))
        put(copy, truth ? @"true" : @"false");
    else put(copy, @"null");
}

static void putObject(PageCopy *copy, CGPDFObjectRef object, int depth) {
    CGPDFArrayRef array = NULL;
    CGPDFDictionaryRef dictionary = NULL;
    CGPDFStreamRef stream = NULL;
    if (depth > copiedDepthLimit) {
        put(copy, @"null");
    } else if (CGPDFObjectGetValue(object, kCGPDFObjectTypeStream, &stream)) {
        putReference(copy, stream);
    } else if (CGPDFObjectGetValue(object, kCGPDFObjectTypeDictionary, &dictionary)) {
        put(copy, @"<<");
        putEntries(copy, dictionary, NO, depth);
        put(copy, @">>");
    } else if (CGPDFObjectGetValue(object, kCGPDFObjectTypeArray, &array)) {
        putArray(copy, array, depth);
    } else {
        putScalar(copy, object);
    }
}

static BOOL isImage(CGPDFDictionaryRef dictionary) {
    const char *subtype = NULL;
    return dictionary && CGPDFDictionaryGetName(dictionary, "Subtype", &subtype) && strcmp(subtype, "Image") == 0;
}

static NSData *copiedContent(CGPDFStreamRef stream) {
    CGPDFDataFormat format = CGPDFDataFormatRaw;
    if (isImage(CGPDFStreamGetDictionary(stream))) return nil;
    NSData *content = CFBridgingRelease(CGPDFStreamCopyData(stream, &format));
    return format == CGPDFDataFormatRaw ? content : nil;
}

static void putStream(PageCopy *copy, CGPDFStreamRef stream, size_t number) {
    NSData *content = copiedContent(stream);
    CGPDFDictionaryRef dictionary = CGPDFStreamGetDictionary(stream);
    put(copy, [NSString stringWithFormat:@"%zu 0 obj\n<<", number]);
    if (content && dictionary) putEntries(copy, dictionary, YES, 0);
    else put(copy, @"/Type /XObject /Subtype /Form /BBox [0 0 0 0] ");
    put(copy, [NSString stringWithFormat:@"/Length %lu>>\nstream\n", (unsigned long)content.length]);
    putBytes(copy, content.bytes, content.length);
    put(copy, @"\nendstream\nendobj\n");
}

static void putBox(PageCopy *copy, NSString *name, CGRect box) {
    put(copy, [NSString stringWithFormat:@"/%@ [%.6f %.6f %.6f %.6f] ", name, CGRectGetMinX(box), CGRectGetMinY(box),
                                         CGRectGetMaxX(box), CGRectGetMaxY(box)]);
}

static void putPage(PageCopy *copy, CGPDFPageRef page) {
    CGPDFDictionaryRef dictionary = CGPDFPageGetDictionary(page);
    CGPDFDictionaryRef resources = pageResources(page);
    CGPDFObjectRef contents = NULL;
    CGPDFReal unit = 0;
    put(copy, @"3 0 obj\n<</Type /Page /Parent 2 0 R ");
    putBox(copy, @"MediaBox", CGPDFPageGetBoxRect(page, kCGPDFMediaBox));
    putBox(copy, @"CropBox", CGPDFPageGetBoxRect(page, kCGPDFCropBox));
    put(copy, [NSString stringWithFormat:@"/Rotate %d ", quarterTurns(page)]);
    if (CGPDFDictionaryGetNumber(dictionary, "UserUnit", &unit) && isfinite(unit) && unit > 0) {
        put(copy, @"/UserUnit ");
        putNumber(copy, unit);
        put(copy, @" ");
    }
    put(copy, @"/Resources <<");
    if (resources) putEntries(copy, resources, NO, 0);
    put(copy, @">> ");
    if (CGPDFDictionaryGetObject(dictionary, "Contents", &contents)) {
        put(copy, @"/Contents ");
        putObject(copy, contents, 0);
    }
    put(copy, @">>\nendobj\n");
}

static void putTable(PageCopy *copy, NSArray<NSNumber *> *offsets) {
    NSUInteger table = copy->out.length;
    put(copy, [NSString stringWithFormat:@"xref\n0 %lu\n0000000000 65535 f \n", (unsigned long)offsets.count + 1]);
    for (NSNumber *offset in offsets) put(copy, [NSString stringWithFormat:@"%010lu 00000 n \n", offset.unsignedLongValue]);
    put(copy, [NSString stringWithFormat:@"trailer\n<</Size %lu /Root 1 0 R>>\nstartxref\n%lu\n%%%%EOF\n",
                                         (unsigned long)offsets.count + 1, (unsigned long)table]);
}

static NSData *pageCopy(CGPDFPageRef source) {
    if (!CGPDFPageGetDictionary(source) || !drawable(CGPDFPageGetBoxRect(source, kCGPDFCropBox).size)) return nil;
    NSMutableData *out = [NSMutableData data];
    NSMutableArray<NSValue *> *streams = [NSMutableArray array];
    NSMutableDictionary<NSValue *, NSNumber *> *numbers = [NSMutableDictionary dictionary];
    NSMutableArray<NSNumber *> *offsets = [NSMutableArray array];
    PageCopy copy = {out, streams, numbers, NO};
    put(&copy, @"%PDF-1.7\n");
    [offsets addObject:@(out.length)];
    put(&copy, @"1 0 obj\n<</Type /Catalog /Pages 2 0 R>>\nendobj\n");
    [offsets addObject:@(out.length)];
    put(&copy, @"2 0 obj\n<</Type /Pages /Kids [3 0 R] /Count 1>>\nendobj\n");
    [offsets addObject:@(out.length)];
    putPage(&copy, source);
    for (NSUInteger next = 0; next < streams.count && !copy.failed; next++) {
        @autoreleasepool {
            [offsets addObject:@(out.length)];
            putStream(&copy, streams[next].pointerValue, firstCopiedStream + next);
        }
    }
    putTable(&copy, offsets);
    return copy.failed ? nil : out;
}

static PDFDocument *textCopy(CGPDFPageRef source) {
    if (!source || !pageMayHaveText(source)) return nil;
    NSData *copy = pageCopy(source);
    PDFDocument *document = copy ? [[PDFDocument alloc] initWithData:copy] : nil;
    return document.pageCount ? document : nil;
}

static CGPDFPageRef streamedPage(void *opened, size_t index) {
    CGPDFDocumentRef document = kladde_opened_streamed(opened);
    if (!document || index >= CGPDFDocumentGetNumberOfPages(document)) return NULL;
    return CGPDFDocumentGetPage(document, index + 1);
}

static size_t openedPageCount(void *opened) {
    CGPDFDocumentRef streamed = kladde_opened_streamed(opened);
    if (streamed) return CGPDFDocumentGetNumberOfPages(streamed);
    PDFDocument *document = kladde_opened_document(opened);
    return document && !document.isLocked ? document.pageCount : 0;
}

size_t kladde_pdf_page_count(void *opened) {
    @autoreleasepool {
        return openedPageCount(opened);
    }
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
    return atWorkPriority(^int {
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
    return (size_t)MAX(0, atWorkPriority(^int {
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

static CGImageRef openedPageImage(void *opened, size_t index, size_t edge) {
    CGPDFPageRef streamed = streamedPage(opened, index);
    if (streamed) return renderStreamed(streamed, YES, edge);
    return pdfPageImage(kladde_opened_document(opened), index, edge);
}

size_t kladde_pdf_preview(void *opened, size_t index, size_t edge, void *result,
                          void (*copy)(void *, const uint8_t *, size_t)) {
    if (!edge || edge > imageEdge) return 0;
    @autoreleasepool {
        @try {
            CGImageRef image = openedPageImage(opened, index, edge);
            if (!image) return 0;
            sendJpeg(image, result, copy);
            CGImageRelease(image);
            return openedPageCount(opened);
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

static CGImageRef regionDrawing(CGSize shown, PageDrawing draw, CGRect region, size_t edge) {
    if (!drawable(shown)) return NULL;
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
    draw(context);
    CGImageRef image = CGBitmapContextCreateImage(context);
    CGContextRelease(context);
    return image;
}

static CGImageRef openedRegionImage(void *opened, size_t index, CGRect region, size_t edge) {
    CGPDFPageRef streamed = streamedPage(opened, index);
    if (streamed) return regionDrawing(kladde_streamed_size(streamed), streamedDrawing(streamed), region, edge);
    PDFDocument *document = kladde_opened_document(opened);
    if (!document || document.isLocked || index >= document.pageCount) return NULL;
    PDFPage *page = [document pageAtIndex:index];
    return page.pageRef ? regionDrawing(kladde_shown_size(page), kitDrawing(page), region, edge) : NULL;
}

size_t kladde_pdf_region(void *opened, size_t index, const float *region, size_t edge, void *result,
                         void (*copy)(void *, const uint8_t *, size_t)) {
    if (!edge || edge > regionEdge || !region || !validRegion(region)) return 0;
    @autoreleasepool {
        @try {
            CGRect area = CGRectMake(region[0], region[1], region[2], region[3]);
            CGImageRef image = openedRegionImage(opened, index, area, edge);
            if (!image) return 0;
            sendJpeg(image, result, copy);
            CGImageRelease(image);
            return openedPageCount(opened);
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

static NSArray<NSDictionary *> *recognizedTextLines(NSArray<VNRecognizedTextObservation *> *found) {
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

static PDFDocument *textDocument(void *opened, size_t index, size_t *at) {
    CGPDFPageRef streamed = streamedPage(opened, index);
    *at = streamed ? 0 : index;
    if (streamed) return textCopy(streamed);
    PDFDocument *document = kladde_opened_document(opened);
    return document && !document.isLocked && index < document.pageCount ? document : nil;
}

static CGImageRef grayPage(void *opened, size_t index) {
    CGPDFPageRef streamed = streamedPage(opened, index);
    if (streamed) return renderStreamed(streamed, NO, imageEdge);
    PDFDocument *document = kladde_opened_document(opened);
    if (!document || document.isLocked || index >= document.pageCount) return NULL;
    PDFPage *page = [document pageAtIndex:index];
    return page.pageRef ? renderPage(page, NO, imageEdge) : NULL;
}

int kladde_pdf_text_lines(void *opened, size_t index, void *result, void (*copy)(void *, const uint8_t *, size_t),
                          void **image) {
    @autoreleasepool {
        @try {
            if (!image) return 0;
            size_t at = 0;
            PDFDocument *document = textDocument(opened, index, &at);
            PDFPage *page = document ? [document pageAtIndex:at] : nil;
            NSArray *lines = page ? embeddedLines(page) : nil;
            if (lines.count) return sendLines(lines, page.rotation, result, copy) ? 1 : 0;
            NSArray<VNRecognizedTextObservation *> *known = knownLines(opened, index);
            if (known) return sendLines(recognizedTextLines(known), 0, result, copy) ? 1 : 0;
            *image = (void *)grayPage(opened, index);
            return *image ? 2 : 0;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

int kladde_recognized_text_lines(void *opened, size_t index, void *image, void *result,
                                 void (*copy)(void *, const uint8_t *, size_t)) {
    if (!image) return 0;
    @autoreleasepool {
        @try {
            NSArray<VNRecognizedTextObservation *> *lines = pageLines(opened, index, (CGImageRef)image);
            return lines && sendLines(recognizedTextLines(lines), 0, result, copy) ? 1 : 0;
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

size_t kladde_pdf_find_boxes(void *opened, size_t index, const char *term, float *boxes, size_t capacity,
                             void **image) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity || !image) return 0;
            Found into = {boxes, NULL, capacity, 0, 0, 0};
            size_t at = 0;
            PDFDocument *document = textDocument(opened, index, &at);
            if (document) textBoxes([document pageAtIndex:at], wanted, &into);
            if (into.count) return into.count;
            NSArray<VNRecognizedTextObservation *> *known = knownLines(opened, index);
            if (known) boxesInLines(known, wanted, &into);
            else *image = (void *)grayPage(opened, index);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

size_t kladde_recognized_find_boxes(void *opened, size_t index, void *image, const char *term, float *boxes,
                                    size_t capacity) {
    if (!image) return 0;
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            Found into = {boxes, NULL, capacity, 0, 0, 0};
            if (wanted.length && capacity) boxesInLines(pageLines(opened, index, (CGImageRef)image), wanted, &into);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        } @finally {
            CGImageRelease((CGImageRef)image);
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

typedef void (^PageFind)(size_t index, BOOL known);

static void searchPage(Found *into, BOOL known, void (^byText)(void), void (^byImage)(void)) {
    uint32_t before = into->matches;
    byText();
    if (into->matches > before || !known) return;
    byImage();
    if (into->matches == before) markPage(into);
}

static size_t findInPages(NSRange pages, NSString *term, NSArray<NSString *> *indexed, Found *into, PageFind find) {
    size_t index = pages.location;
    for (; index < NSMaxRange(pages) && !isFull(into); index++) {
        @autoreleasepool {
            size_t place = index - pages.location;
            BOOL known = place < indexed.count;
            if (known && !mentions(indexed[place], term)) continue;
            into->page = (uint32_t)index;
            find(index, known);
        }
    }
    return index;
}

static NSRange searchedPages(size_t first, size_t end, size_t count) {
    size_t last = MIN(end, MIN(count, searchPageLimit));
    return first < last ? NSMakeRange(first, last - first) : NSMakeRange(first, 0);
}

static void findInDocument(PDFDocument *document, NSString *term, NSArray<NSString *> *indexed, size_t first,
                           size_t end, Found *into) {
    if (!document || document.isLocked) return;
    findInPages(searchedPages(first, end, document.pageCount), term, indexed, into, ^(size_t index, BOOL known) {
        PDFPage *page = [document pageAtIndex:index];
        searchPage(into, known, ^{ textBoxes(page, term, into); }, ^{ recognizedPage(page, term, into); });
    });
}

static size_t findInOpened(void *opened, NSString *term, NSArray<NSString *> *indexed, size_t first, size_t end,
                           Found *into) {
    NSRange pages = searchedPages(first, end, openedPageCount(opened));
    return findInPages(pages, term, indexed, into, ^(size_t index, BOOL known) {
        size_t at = 0;
        uint32_t before = into->matches;
        PDFDocument *document = textDocument(opened, index, &at);
        if (document) textBoxes([document pageAtIndex:at], term, into);
        if (into->matches == before) boxesInLines(knownLines(opened, index), term, into);
        if (into->matches == before && known) markPage(into);
    });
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
            if (pdf) findInDocument([[PDFDocument alloc] initWithData:data], wanted, indexed, 0, SIZE_MAX, &into);
            else findInImage(data, wanted, indexed, &into);
            return into.count;
        } @catch (NSException *exception) {
            return 0;
        }
    }
}

size_t kladde_pdf_find_all(void *opened, const char *term, const uint8_t *known, size_t knownLength, size_t knownPages,
                           size_t *pages, uint32_t *matches, uint32_t *places, float *boxes, size_t capacity) {
    @autoreleasepool {
        @try {
            NSString *wanted = [NSString stringWithUTF8String:term];
            if (!wanted.length || !capacity || !pages || !matches) return 0;
            NSArray<NSString *> *indexed = indexedPages(known, knownLength, knownPages);
            Found into = {boxes, places, capacity, 0, *matches, 0};
            pages[0] = findInOpened(opened, wanted, indexed, pages[0], pages[1], &into);
            *matches = into.matches;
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
