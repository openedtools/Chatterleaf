import RecordingKit
import Testing

@Test func aLineIsUnsureByTheDesktopsLimits() {
    #expect([nil, 1, 0.75, .nan, -1].allSatisfy { Unsure($0) == nil })
    #expect(Unsure(0.74) == .some && Unsure(0.5) == .some)
    #expect(Unsure(0.49) == .very && Unsure(0) == .very)
}
