// The small files any device may write (sync-format.md sections 9a, 9b and 12): a meeting's title
// and folder, what each device is, and the mark that a folder was deleted.

import Foundation

/// `_filing/<note id>.json`: when it exists it decides the meeting's title and folder.
public struct Filing: Equatable, Sendable {
    public var id: String
    public var title: String
    /// A folder's ID, or nil for no folder
    public var folder: String?
    public var updated: String
    public var updatedBy: String

    public init(id: String, title: String, folder: String?, updated: String, updatedBy: String) {
        self.id = id
        self.title = title
        self.folder = folder
        self.updated = updated
        self.updatedBy = updatedBy
    }
}

private struct FilingFile: Decodable {
    let quire: Int64
    let id: String
    let title: String
    let folder: String?
    let updated: String
    let updated_by: String
}

public func parseFiling(_ data: Data) throws -> Filing {
    guard data.count <= maxFolderBytes else { throw FormatError("filing file too large") }
    let f = try decodeStrict(FilingFile.self, data)
    let title = f.title.split(whereSeparator: \.isNewline).joined(separator: " ").trimmingCharacters(in: .whitespaces)
    guard isULID(f.id), f.folder.map(isULID) ?? true, !title.isEmpty, title.count <= 500, parseTimestamp(f.updated) != nil else {
        throw FormatError("not a filing file")
    }
    return Filing(id: f.id, title: title, folder: f.folder, updated: f.updated, updatedBy: f.updated_by)
}

public func renderFiling(_ f: Filing) -> String {
    "{\"quire\":\(formatLevel),\"id\":\(jsonString(f.id)),\"title\":\(jsonString(nfc(f.title))),\"folder\":\(f.folder.map(jsonString) ?? "null"),\"updated\":\(jsonString(f.updated)),\"updated_by\":\(jsonString(f.updatedBy))}\n"
}

public func isDeviceID(_ id: String) -> Bool { id.wholeMatch(of: /dev-[0-9a-f]{8}/) != nil }

private struct DeviceFile: Decodable {
    let id: String
    let name: String
}

/// A device's general name ("Mac") from `_devices/<device id>.json`
func parseDeviceName(_ data: Data, id: String) -> String? {
    guard let d = try? decodeStrict(DeviceFile.self, data), d.id == id else { return nil }
    let name = String(d.name.filter { !$0.isNewline }.prefix(40)).trimmingCharacters(in: .whitespaces)
    return name.isEmpty ? nil : name
}

/// `name` is general, never the one a person gave the device: that often holds their own.
public func renderDevice(id: String, name: String) -> String {
    "{\"quire\":\(formatLevel),\"id\":\(jsonString(id)),\"name\":\(jsonString(name)),\"platform\":\"ios\"}\n"
}

private struct TombstoneFile: Decodable { let id: String }

/// What a `_deleted.json` says was deleted, or nil when it cannot be read
public func tombstoneID(_ data: Data) -> String? { (try? decodeStrict(TombstoneFile.self, data))?.id }

/// The mark that a folder or a meeting was deleted (section 12)
public func renderTombstone(id: String, deviceID: String, at: String) -> String {
    "{\"id\":\(jsonString(id)),\"deleted_at\":\(jsonString(at)),\"deleted_by\":\(jsonString(deviceID)),\"folder_at_deletion\":null}\n"
}

/// A vault timestamp (UTC, milliseconds, a trailing Z, section 3), or nil for anything else.
public func parseTimestamp(_ text: String) -> Date? {
    guard text.wholeMatch(of: /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/) != nil else { return nil }
    return try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true, timeZone: .gmt))
}
