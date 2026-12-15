// Which device this is, for the app's own text (spec-ipad.md F-PAD-11).

import RecordingKit
import UIKit

/// "iPhone" or "iPad". Set once at launch, before anything else runs, and only read after that,
/// so background work can use it too.
nonisolated(unsafe) private(set) var deviceName = "iPhone"

@MainActor func learnDeviceName() {
    deviceName = UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
}

/// The app's own text, naming the device it runs on. Never for text a person wrote.
func here(_ text: String) -> String { worded(text, for: deviceName) }
