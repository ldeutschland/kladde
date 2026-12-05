import CoreGraphics
import CoreText
import Foundation
import Vision

private enum ScanPage {
    static let width: CGFloat = 595
    static let fill: CGFloat = 0.8
    static let languages = ["de-DE", "en-US"]
}

private func recognized(_ image: CGImage) -> [VNRecognizedTextObservation] {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ScanPage.languages
    request.usesLanguageCorrection = true
    try? VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
    return request.results ?? []
}

private func drawInvisible(_ text: String, in frame: CGRect, on context: CGContext) {
    guard frame.width > 0, frame.height > 0 else { return }
    let font = CTFontCreateWithName("Helvetica" as CFString, frame.height * ScanPage.fill, nil)
    let attributed = NSAttributedString(string: text, attributes: [.init(kCTFontAttributeName as String): font])
    let line = CTLineCreateWithAttributedString(attributed)
    let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
    guard width > 0 else { return }
    context.saveGState()
    context.setTextDrawingMode(.invisible)
    context.textMatrix = CGAffineTransform(scaleX: frame.width / width, y: 1)
    context.textPosition = CGPoint(x: frame.minX, y: frame.minY + frame.height * (1 - ScanPage.fill) / 2)
    CTLineDraw(line, context)
    context.restoreGState()
}

func writeScannedPDF(_ pages: [CGImage], to url: URL) -> Bool {
    guard let first = pages.first, first.width > 0 else { return false }
    var media = CGRect(x: 0, y: 0, width: ScanPage.width, height: ScanPage.width * CGFloat(first.height) / CGFloat(first.width))
    guard let context = CGContext(url as CFURL, mediaBox: &media, nil) else { return false }
    for image in pages where image.width > 0 {
        var page = CGRect(x: 0, y: 0, width: ScanPage.width, height: ScanPage.width * CGFloat(image.height) / CGFloat(image.width))
        let box = NSData(bytes: &page, length: MemoryLayout<CGRect>.size)
        context.beginPDFPage([kCGPDFContextMediaBox as String: box] as CFDictionary)
        context.draw(image, in: page)
        for observation in recognized(image) {
            guard let candidate = observation.topCandidates(1).first else { continue }
            let normal = observation.boundingBox
            let frame = CGRect(
                x: normal.minX * page.width,
                y: normal.minY * page.height,
                width: normal.width * page.width,
                height: normal.height * page.height
            )
            drawInvisible(candidate.string, in: frame, on: context)
        }
        context.endPDFPage()
    }
    context.closePDF()
    return true
}
