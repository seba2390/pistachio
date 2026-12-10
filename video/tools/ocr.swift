import Vision
import AppKit
// ocr <png>... : prints "<file>\t<text>" for every recognized line
for path in CommandLine.arguments.dropFirst() {
    guard let img = NSImage(contentsOfFile: path),
          let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { continue }
    let req = VNRecognizeTextRequest()
    req.recognitionLevel = .accurate
    req.usesLanguageCorrection = false
    try? VNImageRequestHandler(cgImage: cg).perform([req])
    for o in req.results ?? [] {
        if let t = o.topCandidates(1).first { print("\(path)\t\(t.string)") }
    }
}
