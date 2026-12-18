#import <Foundation/Foundation.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

size_t kladde_mime_type(const char *extension, char *buffer, size_t capacity) {
    @autoreleasepool {
        if (!extension || !buffer || capacity == 0) {
            return 0;
        }
        NSString *text = [NSString stringWithUTF8String:extension];
        UTType *type = text.length ? [UTType typeWithFilenameExtension:text] : nil;
        NSString *mime = type.preferredMIMEType;
        if (!mime) {
            return 0;
        }
        NSData *bytes = [mime dataUsingEncoding:NSUTF8StringEncoding];
        if (!bytes || bytes.length >= capacity) {
            return 0;
        }
        memcpy(buffer, bytes.bytes, bytes.length);
        return bytes.length;
    }
}
