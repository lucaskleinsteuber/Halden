import HaldenFaces
import HaldenKit
import ImageIO
import UIKit

/// What reading text and faces costs on a real iPhone: started with the argument
/// `-measure-reading`, the app reads the JPEGs in Documents/Measure and prints the times
/// (`xcrun devicectl device process launch --console`). Nothing is sent anywhere.
enum Measure {
    static func run() async {
        await MainActor.run { UIApplication.shared.isIdleTimerDisabled = true }
        let folder = URL.documentsDirectory.appending(path: "Measure", directoryHint: .isDirectory)
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
            .filter { $0.hasSuffix(".jpg") }
            .sorted()
        do {
            guard let finder = try await FaceModels.finder(fetch: true) else {
                return say("no face models")
            }
            say("start: \(names.count) photos, thermal \(ProcessInfo.processInfo.thermalState.rawValue)")
            var text = 0.0
            var faces = 0.0
            var lines = 0
            var found = 0
            let started = Date()
            for name in names {
                let url = folder.appending(path: name)
                guard let picture = PhotoText.picture(CGImageSourceCreateWithURL(url as CFURL, nil)) else {
                    continue
                }
                var at = Date()
                let read = try PhotoText.read(picture).lines.count
                let textTime = Date().timeIntervalSince(at)
                at = Date()
                let people = try finder.faces(in: picture).count
                let faceTime = Date().timeIntervalSince(at)
                text += textTime
                faces += faceTime
                lines += read
                found += people
                say(
                    String(
                        format: "%@ %dx%d text %.2f s (%d lines) faces %.2f s (%d)", name, picture.width,
                        picture.height, textTime, read, faceTime, people))
            }
            let count = Double(max(names.count, 1))
            say(
                String(
                    format:
                        "done: %.0f s; per photo text %.2f s, faces %.2f s; %d lines, %d faces; thermal %d, memory %d MB",
                    Date().timeIntervalSince(started), text / count, faces / count, lines, found,
                    ProcessInfo.processInfo.thermalState.rawValue, memory()))
        } catch {
            say("failed: \(error)")
        }
    }

    private static func say(_ line: String) {
        print("MEASURE \(line)")
        fflush(stdout)
    }

    /// The app's memory use in MB, as iOS counts it.
    private static func memory() -> Int {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return result == KERN_SUCCESS ? Int(info.phys_footprint / 1_048_576) : 0
    }
}
