//! The retention choice and when one recording's audio falls due. Pure: no files, no library, the
//! time is passed in.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// How long a recording's audio stays after the recording is finished. Stored as the earlier app
/// stores it (`off`, `h24`, `d7`, `d14`, `d30`, `keep`), in `retention_state.default_retention` for
/// the setting and `meetings.audio_retention` for each meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retention {
    /// Gone once the transcript is saved ("off" in the library: no audio is kept)
    #[serde(rename = "off")]
    AfterSave,
    #[serde(rename = "h24")]
    Day,
    #[serde(rename = "d7")]
    Week,
    #[serde(rename = "d14")]
    TwoWeeks,
    #[serde(rename = "d30")]
    Month,
    /// Kept until the person deletes it
    #[serde(rename = "keep")]
    Always,
}

impl Retention {
    pub const EVERY: [Retention; 6] = [
        Retention::AfterSave,
        Retention::Day,
        Retention::Week,
        Retention::TwoWeeks,
        Retention::Month,
        Retention::Always,
    ];

    pub fn stored(self) -> &'static str {
        match self {
            Retention::AfterSave => "off",
            Retention::Day => "h24",
            Retention::Week => "d7",
            Retention::TwoWeeks => "d14",
            Retention::Month => "d30",
            Retention::Always => "keep",
        }
    }

    pub fn from_stored(text: &str) -> Option<Retention> {
        let text = text.trim();
        Retention::EVERY.into_iter().find(|r| r.stored() == text)
    }

    /// How long the audio stays; None when it stays until deleted by hand
    pub fn lasts(self) -> Option<Duration> {
        match self {
            Retention::AfterSave => Some(Duration::zero()),
            Retention::Day => Some(Duration::hours(24)),
            Retention::Week => Some(Duration::days(7)),
            Retention::TwoWeeks => Some(Duration::days(14)),
            Retention::Month => Some(Duration::days(30)),
            Retention::Always => None,
        }
    }

    /// When audio finished at `finished` is due to go
    pub fn due_at(self, finished: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.lasts().map(|d| finished + d)
    }
}

/// One meeting's audio, as the library records it
#[derive(Debug, Clone, PartialEq)]
pub struct AudioFacts {
    pub retention: Option<Retention>,
    pub expires_at: Option<DateTime<Utc>>,
    pub finalized_at: Option<DateTime<Utc>>,
    /// "present", "none" or "deleted"
    pub state: String,
}

/// What may happen to one meeting's audio now
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The recording was never finished and stamped: never touched
    Unfinished,
    /// There is no audio to delete
    NoAudio,
    /// Kept: no retention, Keep, or no deadline
    Kept,
    NotYet,
    Due,
}

/// Due means `now` has reached the deadline (not a moment before)
pub fn verdict(facts: &AudioFacts, now: DateTime<Utc>) -> Verdict {
    if facts.finalized_at.is_none() {
        return Verdict::Unfinished;
    }
    if facts.state != "present" {
        return Verdict::NoAudio;
    }
    match (facts.retention, facts.expires_at) {
        (Some(r), Some(deadline)) if r != Retention::Always => {
            if now >= deadline {
                Verdict::Due
            } else {
                Verdict::NotYet
            }
        }
        _ => Verdict::Kept,
    }
}

/// Many recordings due at once wait for a yes: more than 20, or (from 4 on) more than a quarter of
/// the recordings that still have audio
pub fn ask_first(due: usize, with_audio: usize) -> bool {
    due > 20 || (due >= 4 && due * 4 > with_audio)
}

/// The clock reads more than five minutes earlier than a time already seen: deleting pauses
pub fn clock_went_back(now: DateTime<Utc>, latest_seen: Option<DateTime<Utc>>) -> bool {
    latest_seen.is_some_and(|seen| now + Duration::minutes(5) < seen)
}

/// Time since some fixed moment, counting time asleep, never set by anyone: what the wall clock
/// is checked against
pub fn steady_now() -> std::time::Duration {
    #[cfg(unix)]
    {
        // The Mac's CLOCK_MONOTONIC counts sleep; Linux needs CLOCK_BOOTTIME for that
        #[cfg(target_os = "linux")]
        let id = libc::CLOCK_BOOTTIME;
        #[cfg(not(target_os = "linux"))]
        let id = libc::CLOCK_MONOTONIC;
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: clock_gettime writes into the timespec it is given and nothing else
        if unsafe { libc::clock_gettime(id, &mut t) } == 0 {
            return std::time::Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.clamp(0, 999_999_999) as u32);
        }
    }
    // Windows' steady clock (the performance counter) goes on while asleep
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// The clock moved more than a day further than the time that really passed (measured by the
/// computer's steady clock since `then`): deleting pauses until the person says the time is right
pub fn clock_jumped(then: DateTime<Utc>, passed: std::time::Duration, now: DateTime<Utc>) -> bool {
    let passed = Duration::from_std(passed).unwrap_or(Duration::MAX);
    now - then > passed + Duration::days(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_clock_that_leaps_ahead_is_noticed_but_time_that_really_passed_is_not() {
        let then = at(1, 9);
        let hour = std::time::Duration::from_secs(3600);
        assert!(!clock_jumped(then, hour, then + Duration::hours(1)));
        assert!(clock_jumped(then, hour, then + Duration::days(3)));
        assert!(!clock_jumped(then, hour * 30, then + Duration::hours(30)));
        assert!(!clock_jumped(then, hour, then + Duration::hours(20)));
    }

    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
    }

    fn facts(r: Retention, finished: DateTime<Utc>) -> AudioFacts {
        AudioFacts {
            retention: Some(r),
            expires_at: r.due_at(finished),
            finalized_at: Some(finished),
            state: "present".into(),
        }
    }

    #[test]
    fn each_choice_falls_due_exactly_at_its_deadline() {
        let finished = at(3, 9);
        for r in Retention::EVERY {
            let f = facts(r, finished);
            match r.lasts() {
                Some(d) => {
                    assert_eq!(verdict(&f, finished + d), Verdict::Due, "{r:?}");
                    assert_eq!(verdict(&f, finished + d - Duration::milliseconds(1)), Verdict::NotYet, "{r:?}");
                }
                None => assert_eq!(verdict(&f, finished + Duration::days(9000)), Verdict::Kept),
            }
        }
    }

    #[test]
    fn unfinished_or_audio_less_meetings_are_never_due() {
        let mut f = facts(Retention::AfterSave, at(3, 9));
        f.finalized_at = None;
        assert_eq!(verdict(&f, at(20, 0)), Verdict::Unfinished);
        for state in ["none", "deleted"] {
            let mut f = facts(Retention::AfterSave, at(3, 9));
            f.state = state.into();
            assert_eq!(verdict(&f, at(20, 0)), Verdict::NoAudio);
        }
        // No retention stamped, or a deadline missing: kept
        let mut f = facts(Retention::Week, at(3, 9));
        f.expires_at = None;
        assert_eq!(verdict(&f, at(30, 0)), Verdict::Kept);
        f.retention = None;
        assert_eq!(verdict(&f, at(30, 0)), Verdict::Kept);
        // Keep with a stray deadline still keeps
        let mut f = facts(Retention::Always, at(3, 9));
        f.expires_at = Some(at(4, 9));
        assert_eq!(verdict(&f, at(30, 0)), Verdict::Kept);
    }

    #[test]
    fn stored_names_are_the_earlier_apps() {
        let names: Vec<&str> = Retention::EVERY.iter().map(|r| r.stored()).collect();
        assert_eq!(names, ["off", "h24", "d7", "d14", "d30", "keep"]);
        for r in Retention::EVERY {
            assert_eq!(Retention::from_stored(r.stored()), Some(r));
            assert_eq!(serde_json::to_value(r).unwrap(), r.stored());
        }
        assert_eq!(Retention::from_stored("forever"), None);
    }

    #[test]
    fn many_at_once_and_a_clock_that_went_back_wait() {
        assert!(ask_first(21, 5000));
        assert!(!ask_first(20, 5000));
        assert!(ask_first(5, 16));
        assert!(!ask_first(4, 16));
        assert!(!ask_first(3, 3));
        assert!(clock_went_back(at(3, 9), Some(at(3, 10))));
        assert!(!clock_went_back(at(3, 9), Some(at(3, 9) + Duration::minutes(4))));
        assert!(!clock_went_back(at(3, 9), None));
    }
}
