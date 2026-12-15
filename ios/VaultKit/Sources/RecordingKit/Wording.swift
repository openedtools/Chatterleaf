// The app's text is written for the iPhone; on another device it names that device instead
// (spec-ipad.md F-PAD-11), so what it says about where recordings stay is true there too.

public func worded(_ text: String, for device: String) -> String {
    guard device != "iPhone" else { return text }
    return text.replacing("iPhone", with: device).replacing("the phone", with: "the \(device)")
}
