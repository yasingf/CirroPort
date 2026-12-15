#import <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <stdbool.h>

CGPDFDocumentRef cp_pdf_open(const uint8_t *bytes, size_t len, uint32_t *count) {
    CFDataRef data = CFDataCreate(NULL, bytes, (CFIndex)len);
    if (!data) return NULL;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CFRelease(data);
    if (!provider) return NULL;
    CGPDFDocumentRef doc = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    if (!doc) return NULL;
    size_t pages = CGPDFDocumentGetNumberOfPages(doc);
    if (!CGPDFDocumentIsUnlocked(doc) || !pages || pages > INT32_MAX) {
        CGPDFDocumentRelease(doc);
        return NULL;
    }
    *count = (uint32_t)pages;
    return doc;
}

bool cp_pdf_size(CGPDFDocumentRef doc, uint32_t i, uint32_t edge, uint32_t *w, uint32_t *h) {
    CGPDFPageRef page = CGPDFDocumentGetPage(doc, i+1);
    if (!page) return false;
    CGSize size = CGPDFPageGetBoxRect(page, kCGPDFCropBox).size;
    double x = size.width, y = size.height;
    if (!isfinite(x) || !isfinite(y) || x <= 0 || y <= 0) return false;
    if (CGPDFPageGetRotationAngle(page) % 180) { x = size.height; y = size.width; }
    *w = (uint32_t)fmax(1, round(x / fmax(x, y) * edge));
    *h = (uint32_t)fmax(1, round(y / fmax(x, y) * edge));
    return true;
}

bool cp_pdf_draw(CGPDFDocumentRef doc, uint32_t i, uint32_t w, uint32_t h, uint8_t *out) {
    CGPDFPageRef page = CGPDFDocumentGetPage(doc, i+1);
    if (!page) return false;
    CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
    if (!rgb) return false;
    CGContextRef ctx = CGBitmapContextCreate(out, w, h, 8, w*4, rgb,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(rgb);
    if (!ctx) return false;
    CGRect rect = CGRectMake(0,0,w,h);
    CGContextSetRGBFillColor(ctx, 1,1,1,1);
    CGContextFillRect(ctx, rect);
    CGContextConcatCTM(ctx, CGPDFPageGetDrawingTransform(page,kCGPDFCropBox,rect,0,true));
    CGContextDrawPDFPage(ctx,page);
    CGContextRelease(ctx);
    return true;
}

void cp_pdf_close(CGPDFDocumentRef doc) { CGPDFDocumentRelease(doc); }
