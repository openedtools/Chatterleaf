// How a meeting is shown in a list: its topic first, and a short date beside it (plan PAA1). The
// desktop's `meetingLabel.ts`, with the same cases in its tests. Only the display changes here;
// the saved name is never touched.

import Foundation

public struct MeetingLabel: Equatable, Sendable {
    public let title: String
    /// When the meeting was; nil when it is not known
    public let when: Date?
    /// The name says nothing about the meeting, so its time is always shown
    public let unnamed: Bool
}

private let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

/// The start written in a default name. It is better than the stored time, which can be when the
/// recording was saved.
private func fromDefaultName(_ title: String, saved: Date?, calendar: Calendar) -> MeetingLabel? {
    // Most names are the person's own: no need to look closer
    guard ["Meeting ", "Meeting, ", "Recording, ", "Thoughts, "].contains(where: title.hasPrefix) else { return nil }
    func date(_ y: Int, _ mo: Int, _ d: Int, _ h: Int, _ mi: Int, _ s: Int, in calendar: Calendar) -> Date? {
        guard (1...12).contains(mo), (1...31).contains(d), h < 24, mi < 60, s < 60 else { return nil }
        return calendar.date(from: DateComponents(year: y, month: mo, day: d, hour: h, minute: mi, second: s))
    }
    func numbers(_ parts: [Substring]) -> [Int] { parts.compactMap { Int($0) } }
    if let m = title.wholeMatch(of: /Meeting (\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})_(\d{2})/) {
        let n = numbers([m.1, m.2, m.3, m.4, m.5, m.6])
        return date(2000 + n[2], n[1], n[0], n[3], n[4], n[5], in: calendar).map { MeetingLabel(title: "New meeting", when: $0, unnamed: true) }
    }
    if let m = title.wholeMatch(of: /Meeting (\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})/) {
        // Written in local time in one place and in UTC in another: the nearer to when it was saved
        let n = numbers([m.1, m.2, m.3, m.4, m.5, m.6])
        var utc = calendar
        utc.timeZone = .gmt
        guard let here = date(n[0], n[1], n[2], n[3], n[4], n[5], in: calendar), let there = date(n[0], n[1], n[2], n[3], n[4], n[5], in: utc) else { return nil }
        func gap(_ d: Date) -> Double { abs(d.timeIntervalSince(saved ?? here)) }
        return MeetingLabel(title: "New meeting", when: gap(there) < gap(here) ? there : here, unnamed: true)
    }
    if let m = title.wholeMatch(of: /(Meeting|Recording|Thoughts), (\d{1,2}) ([A-Za-z]{3}) (\d{4}) (\d{2}):(\d{2})/), let month = months.firstIndex(of: String(m.3)) {
        let n = numbers([m.2, m.4, m.5, m.6])
        return date(n[1], month + 1, n[0], n[2], n[3], 0, in: calendar).map {
            MeetingLabel(title: m.1 == "Thoughts" ? "Thoughts" : "New \(m.1.lowercased())", when: $0, unnamed: true)
        }
    }
    return nil
}

/// The name without what the date beside it already says: a default name, or the meeting's own
/// day in front. Another day in front, or a span of days, is part of the name and stays.
public func meetingLabel(_ title: String, at saved: Date?, timeZone: TimeZone = .current) -> MeetingLabel {
    // The names are always written in the Gregorian calendar, whatever the device shows
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = timeZone
    if let unnamed = fromDefaultName(title.trimmingCharacters(in: .whitespaces), saved: saved, calendar: calendar) { return unnamed }
    let whole = MeetingLabel(title: title, when: saved, unnamed: false)
    guard let saved else { return whole }
    let c = calendar.dateComponents([.year, .month, .day], from: saved)
    let day = String(format: "%04d-%02d-%02d ", c.year!, c.month!, c.day!)
    guard title.hasPrefix(day) else { return whole }
    let rest = title.dropFirst(day.count)
    if rest.prefixMatch(of: /(?i)\W*(to |until |and )?\W*\d{4}-\d{2}-\d{2}/) != nil { return whole }
    let short = rest.drop { " -\u{2013}\u{00B7},_.".contains($0) }.trimmingCharacters(in: .whitespaces)
    return MeetingLabel(title: short.isEmpty ? title : short, when: saved, unnamed: false)
}

/// An unnamed meeting shows how its notes begin, as on the desktop.
public func meetingLabel(_ note: Note) -> MeetingLabel {
    let label = meetingLabel(note.title, at: parseWhen(note.started ?? note.created))
    guard label.unnamed, !note.body.isEmpty, let words = bodySections(note.body).notes.flatMap(firstWords) else { return label }
    return MeetingLabel(title: words, when: label.when, unnamed: true)
}

/// The time today, "Dec 16" this year, "12.16.25" before that. An unnamed meeting keeps its time
/// on other days too, so two from one day can be told apart. Empty when there is no date.
public func shortDate(_ label: MeetingLabel, now: Date = Date(), locale: Locale = .autoupdatingCurrent) -> String {
    guard let when = label.when else { return "" }
    let calendar = Calendar.current
    let time = when.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: locale))
    if calendar.isDate(when, inSameDayAs: now) { return time }
    let day = calendar.isDate(when, equalTo: now, toGranularity: .year)
        ? when.formatted(Date.FormatStyle(locale: locale).month(.abbreviated).day())
        : when.formatted(Date.FormatStyle(locale: locale).year(.twoDigits).month(.twoDigits).day(.twoDigits))
            .split { !$0.isNumber }.joined(separator: ".")
    return label.unnamed ? "\(day), \(time)" : day
}
