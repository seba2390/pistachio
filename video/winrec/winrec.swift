// Records one window (by CGWindowID) to an H.264 .mp4 with ScreenCaptureKit, at the window's
// full pixel size, even while other windows cover it. Stops on SIGINT or SIGTERM.
// Writes "<epoch seconds of the first frame>" to <out>.start, for syncing with an action log.
// Usage: winrec <window id> <out.mp4> [fps]
import AppKit
import AVFoundation
import CoreMedia
import Foundation
import ScreenCaptureKit

_ = NSApplication.shared
NSApp.setActivationPolicy(.prohibited)
let args = CommandLine.arguments
guard args.count >= 4, (args.count - 2) % 2 == 0, let parsedFPS = Int32(args[1]) else {
    FileHandle.standardError.write("usage: winrec <fps> <window id> <out.mp4> [<window id> <out.mp4> ...]\n".data(using: .utf8)!)
    exit(2)
}

let fps: Int32 = parsedFPS
final class Recorder: NSObject, SCStreamOutput, SCStreamDelegate {
    let targetWindowID: UInt32
    let outURL: URL
    init(id: UInt32, out: URL) { targetWindowID = id; outURL = out; super.init() }
    var writer: AVAssetWriter!
    var input: AVAssetWriterInput!
    var stream: SCStream!
    var started = false
    var lastTime = CMTime.invalid
    lazy var queue = DispatchQueue(label: "winrec-\(targetWindowID)")

    func start() async throws {
        try? FileManager.default.removeItem(at: outURL)
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let window = content.windows.first(where: { $0.windowID == targetWindowID }) else {
            throw NSError(domain: "winrec", code: 1, userInfo: [NSLocalizedDescriptionKey: "no window \(targetWindowID)"])
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let scale = CGFloat(filter.pointPixelScale)
        let width = Int(window.frame.width * scale) & ~1
        let height = Int(window.frame.height * scale) & ~1
        let config = SCStreamConfiguration()
        config.width = width
        config.height = height
        config.minimumFrameInterval = CMTime(value: 1, timescale: fps)
        config.showsCursor = false
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.queueDepth = 8
        config.ignoreShadowsSingleWindow = true

        writer = try AVAssetWriter(outputURL: outURL, fileType: .mp4)
        input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: 24_000_000,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
            ],
        ])
        input.expectsMediaDataInRealTime = true
        writer.add(input)
        writer.startWriting()

        stream = SCStream(filter: filter, configuration: config, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        print("recording window \(targetWindowID) at \(width)x\(height) to \(outURL.path)")
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, buffer.isValid,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = attachments.first?[.status] as? Int,
              let status = SCFrameStatus(rawValue: raw), status == .complete else { return }
        let time = CMSampleBufferGetPresentationTimeStamp(buffer)
        if !started {
            writer.startSession(atSourceTime: time)
            started = true
            let epoch = Date().timeIntervalSince1970
            try? String(format: "%.3f", epoch).write(toFile: outURL.path + ".start", atomically: true, encoding: .utf8)
        }
        if input.isReadyForMoreMediaData { input.append(buffer) }
        lastTime = time
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        FileHandle.standardError.write("stream \(targetWindowID) stopped: \(error)\n".data(using: .utf8)!)
    }

    func finish() {
        queue.sync {
            input?.markAsFinished()
            let done = DispatchSemaphore(value: 0)
            if started, lastTime.isValid { writer.endSession(atSourceTime: lastTime) }
            writer.finishWriting { done.signal() }
            done.wait()
        }
        print("saved \(outURL.path)")
    }
}

var recorders: [Recorder] = []
var i = 2
while i + 1 < args.count {
    guard let id = UInt32(args[i]) else { exit(2) }
    recorders.append(Recorder(id: id, out: URL(fileURLWithPath: args[i + 1])))
    i += 2
}
for sig in [SIGINT, SIGTERM] {
    signal(sig, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    source.setEventHandler {
        Task {
            for r in recorders { try? await r.stream?.stopCapture() }
            for r in recorders { r.finish() }
            exit(0)
        }
    }
    source.resume()
    _ = Unmanaged.passRetained(source)
}
Task {
    do { for r in recorders { try await r.start() } } catch {
        FileHandle.standardError.write("error: \(error.localizedDescription)\n".data(using: .utf8)!)
        exit(1)
    }
}
dispatchMain()
