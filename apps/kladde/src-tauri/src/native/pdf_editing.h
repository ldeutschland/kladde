#import <PDFKit/PDFKit.h>

CGSize kladde_shown_size(PDFPage *page);
PDFDocument *kladde_opened_document(void *opened);
NSData *kladde_opened_data(void *opened);
CGPDFDocumentRef kladde_opened_streamed(void *opened);
CGSize kladde_streamed_size(CGPDFPageRef page);
