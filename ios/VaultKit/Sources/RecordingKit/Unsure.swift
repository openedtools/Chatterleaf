// A line the speech model was not sure of, with the desktop's limits (desktop/src/lib/recording.ts)

public enum Unsure: Sendable {
    case some, very

    /// `confidence` from 0 to 1, or nil from a model that does not say
    public init?(_ confidence: Float?) {
        guard let confidence, confidence >= 0, confidence < 0.75 else { return nil }
        self = confidence < 0.5 ? .very : .some
    }

    public var words: String {
        self == .very ? "The model was very unsure of this line" : "The model was a little unsure of this line"
    }
}
