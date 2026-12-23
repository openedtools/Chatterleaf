//! The earlier app's daily Windows task, pointed at this app (AE6). The earlier app registered
//! "Quire daily audio check (<account>)" to start its program with `--retention-sweep`, and
//! pointed it again at its own program whenever that moved. Copies installed under the earlier
//! name "Quire" lived in another folder, which the installer now removes (windows/hooks.nsh), so a
//! task made there would start a program that is gone. At start, a shipped Windows build looks at
//! the task and, only when it exists and starts another program, defines it again for this one.
//! At start it never makes the task where there is none, and never removes it.
//!
//! Parity (F-RET-11): the task is made when the person chooses a time for their recordings, taken
//! away when they choose Keep, and shown in the setting with one click to remove it. Someone who
//! removed it is not given it again until they ask (`daily_audio_check` in `preferences.json`).
//! Only a shipped Windows build touches Task Scheduler. Checked by hand on Windows.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::headless::FLAG;
use super::policy::Retention;

/// The task's name for a Windows account, as the earlier app named it
pub fn task_name(user: &str) -> String {
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let who = if user.is_empty() { "this account" } else { user.as_str() };
    format!("Quire daily audio check ({who})")
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The task as Task Scheduler reads it: once a day at noon, as soon as possible after a missed
/// start, on battery too, for at most 10 minutes, never two at once
pub fn definition(exe: &str) -> String {
    let exe = escape(exe);
    [
        r#"<?xml version="1.0" encoding="UTF-16"?>"#,
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">"#,
        "  <RegistrationInfo><Description>Deletes recording audio whose retention period has ended, while Chatterleaf is closed.</Description></RegistrationInfo>",
        "  <Triggers><CalendarTrigger><StartBoundary>2026-01-01T12:00:00</StartBoundary><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger></Triggers>",
        "  <Settings>",
        "    <StartWhenAvailable>true</StartWhenAvailable>",
        "    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
        "    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
        "    <ExecutionTimeLimit>PT10M</ExecutionTimeLimit>",
        "    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
        "  </Settings>",
        &format!("  <Actions><Exec><Command>{exe}</Command><Arguments>{FLAG}</Arguments></Exec></Actions>"),
        "</Task>",
        "",
    ]
    .join("\r\n")
}

/// Whether a task, as Task Scheduler prints it, starts `exe` (paths compared without case;
/// quotes may come back escaped or not)
pub fn starts(task: &str, exe: &str) -> bool {
    let task = task.to_lowercase().replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    task.contains(&format!("<command>{}</command>", exe.to_lowercase()))
}

/// Defined again only when the task exists and starts some other program
pub fn needs_repointing(found: Option<&str>, exe: &str) -> bool {
    found.is_some_and(|task| !starts(task, exe))
}

/// The arguments for `schtasks` that print the task's definition
pub fn query_args(name: &str) -> String {
    format!("/Query /XML /TN \"{name}\"")
}

/// The arguments for `schtasks` that define the task again from a file
pub fn create_args(name: &str, xml: &std::path::Path) -> String {
    format!("/Create /F /TN \"{name}\" /XML \"{}\"", xml.display())
}

/// The arguments for `schtasks` that remove the task
pub fn delete_args(name: &str) -> String {
    format!("/Delete /F /TN \"{name}\"")
}

/// The key in `preferences.json`: false once the person removed the daily check
const WANTED_KEY: &str = "daily_audio_check";

/// Task Scheduler, as far as the daily check needs it (tests use one of their own)
trait Scheduler {
    /// The task's definition; None when there is no such task
    fn find(&self) -> Option<String>;
    /// Makes the task, or defines it again. True when it is there.
    fn make(&self) -> bool;
    /// Removes the task. True when it is gone.
    fn remove(&self) -> bool;
}

/// Puts the task there or takes it away, touching Task Scheduler only when something has to
/// change; returns whether the task is there
fn settle(tasks: &impl Scheduler, wanted: bool) -> bool {
    match (wanted, tasks.find().is_some()) {
        (true, false) => tasks.make(),
        (false, true) => !tasks.remove(),
        (_, there) => there,
    }
}

/// Whether the daily check belongs there: while audio is deleted at all, unless the person
/// removed it
fn belongs(setting: Retention, removed_by_person: bool) -> bool {
    setting != Retention::Always && !removed_by_person
}

fn removed_by_person(data_dir: &Path) -> bool {
    crate::settings::preference(data_dir, WANTED_KEY) == Some(serde_json::Value::Bool(false))
}

/// The daily check as the setting shows it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DailyCheck {
    /// This is a computer that has one (Windows)
    pub available: bool,
    pub on: bool,
}

/// Windows' own Task Scheduler; anywhere else, and in a build under development, nothing
struct System;

#[cfg(all(windows, feature = "shipped"))]
const AVAILABLE: bool = true;
#[cfg(not(all(windows, feature = "shipped")))]
const AVAILABLE: bool = false;

impl Scheduler for System {
    #[cfg(all(windows, feature = "shipped"))]
    fn find(&self) -> Option<String> {
        schtasks(&query_args(&own_name()))
    }
    #[cfg(all(windows, feature = "shipped"))]
    fn make(&self) -> bool {
        own_exe().is_some_and(|exe| define(&own_name(), &exe))
    }
    #[cfg(all(windows, feature = "shipped"))]
    fn remove(&self) -> bool {
        schtasks(&delete_args(&own_name())).is_some()
    }
    #[cfg(not(all(windows, feature = "shipped")))]
    fn find(&self) -> Option<String> {
        None
    }
    #[cfg(not(all(windows, feature = "shipped")))]
    fn make(&self) -> bool {
        false
    }
    #[cfg(not(all(windows, feature = "shipped")))]
    fn remove(&self) -> bool {
        false
    }
}

/// After the retention setting changed: the task follows it
pub async fn follow_setting(data_dir: PathBuf, setting: Retention) {
    let _ = tokio::task::spawn_blocking(move || {
        let wanted = belongs(setting, removed_by_person(&data_dir));
        if AVAILABLE && settle(&System, wanted) != wanted {
            eprintln!("retention: the daily audio check could not be {}", if wanted { "made" } else { "removed" });
        }
    })
    .await;
}

/// The daily check now; with `on`, makes it or removes it first (the person's own choice, which is
/// remembered)
#[tauri::command]
pub async fn daily_check(dir: tauri::State<'_, crate::settings::DataDir>, on: Option<bool>) -> Result<DailyCheck, String> {
    let dir = dir.0.clone();
    tokio::task::spawn_blocking(move || {
        let Some(on) = on.filter(|_| AVAILABLE) else {
            return Ok(DailyCheck {
                available: AVAILABLE,
                on: System.find().is_some(),
            });
        };
        crate::settings::set_preference(&dir, WANTED_KEY, serde_json::Value::Bool(on)).map_err(|e| {
            eprintln!("retention: the daily check choice was not saved: {e:#}");
            "The choice could not be saved.".to_string()
        })?;
        if settle(&System, on) != on {
            return Err(if on { "Windows did not let the daily check be made." } else { "Windows did not let the daily check be removed." }.to_string());
        }
        Ok(DailyCheck { available: true, on })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// How the uninstaller asks for the daily check to be taken away (windows/hooks.nsh)
pub const REMOVE_FLAG: &str = "--remove-daily-check";

/// Takes the daily check away and returns true when started with `--remove-daily-check`: the
/// program is being uninstalled, and the task would start one that is gone
pub fn remove_if_asked() -> bool {
    if !std::env::args().skip(1).any(|a| a == REMOVE_FLAG) {
        return false;
    }
    if AVAILABLE {
        settle(&System, false);
    }
    true
}

/// The definition as Task Scheduler reads a file: UTF-16, little end first, with its mark
pub fn file_bytes(definition: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(definition.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

#[cfg(windows)]
fn schtasks(args: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("schtasks")
        .creation_flags(0x0800_0000) // no console window
        .raw_arg(args)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).replace('\0', ""))
}

#[cfg(windows)]
fn own_name() -> String {
    task_name(&std::env::var("USERNAME").unwrap_or_default())
}

#[cfg(windows)]
fn own_exe() -> Option<String> {
    std::env::current_exe().ok().map(|p| dunce::simplified(&p).to_string_lossy().into_owned())
}

/// Makes the task, or defines it again, to start `exe`
#[cfg(windows)]
fn define(name: &str, exe: &str) -> bool {
    let file = std::env::temp_dir().join(format!("chatterleaf-task-{}.xml", std::process::id()));
    let done = std::fs::write(&file, file_bytes(&definition(exe))).is_ok() && schtasks(&create_args(name, &file)).is_some();
    let _ = std::fs::remove_file(&file);
    done
}

/// At start: the task, if there is one, starts this program
#[cfg(windows)]
pub fn repoint_at_start() {
    let _ = std::thread::Builder::new().name("audio-check-task".into()).spawn(|| {
        let Some(exe) = own_exe() else { return };
        let name = own_name();
        let found = schtasks(&query_args(&name));
        if !needs_repointing(found.as_deref(), &exe) {
            return;
        }
        let done = define(&name, &exe);
        eprintln!("retention: the daily audio check {}", if done { "now starts this app" } else { "could not be pointed at this app" });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = r"C:\Users\Example\AppData\Local\Chatterleaf\quire.exe";
    const OLD: &str = r"C:\Users\Example\AppData\Local\Quire\quire.exe";

    #[test]
    fn the_name_is_the_earlier_apps_for_the_account() {
        assert_eq!(task_name("Sam.Fictional"), "Quire daily audio check (SamFictional)");
        assert_eq!(task_name(""), "Quire daily audio check (this account)");
    }

    #[test]
    fn the_definition_starts_this_program_with_the_flag_inside_the_limit() {
        let xml = definition(r"C:\Program Files\A & B\quire.exe");
        assert!(xml.contains(r"<Command>C:\Program Files\A &amp; B\quire.exe</Command>"));
        assert!(xml.contains("<Arguments>--retention-sweep</Arguments>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT10M</ExecutionTimeLimit>"));
        assert!(xml.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"));
        assert!(starts(&xml, r"c:\program files\a & b\QUIRE.exe"));
        let bytes = file_bytes(&xml);
        assert_eq!(&bytes[..4], &[0xFF, 0xFE, b'<', 0]);
    }

    #[test]
    fn only_a_task_that_starts_another_program_is_defined_again() {
        assert!(!needs_repointing(None, HERE), "no task: none is made");
        assert!(!needs_repointing(Some(&definition(HERE)), HERE));
        assert!(needs_repointing(Some(&definition(OLD)), HERE), "the old folder's program is gone");
        // Task Scheduler may print quotes as they are
        let printed = definition(r#"C:\it's\quire.exe"#).replace("&apos;", "'");
        assert!(!needs_repointing(Some(&printed), r#"C:\it's\quire.exe"#));
    }

    #[test]
    fn the_schtasks_arguments_name_the_task_and_the_file() {
        let name = task_name("Sam");
        assert_eq!(query_args(&name), "/Query /XML /TN \"Quire daily audio check (Sam)\"");
        assert_eq!(
            create_args(&name, std::path::Path::new(r"C:\Temp\t.xml")),
            "/Create /F /TN \"Quire daily audio check (Sam)\" /XML \"C:\\Temp\\t.xml\""
        );
    }

    /// A Task Scheduler that writes down what it was asked
    #[derive(Default)]
    struct Made {
        there: std::cell::Cell<bool>,
        refuses: bool,
        asked: std::cell::RefCell<Vec<&'static str>>,
    }

    impl Scheduler for Made {
        fn find(&self) -> Option<String> {
            self.there.get().then(|| definition(HERE))
        }
        fn make(&self) -> bool {
            self.asked.borrow_mut().push("make");
            self.there.set(!self.refuses);
            !self.refuses
        }
        fn remove(&self) -> bool {
            self.asked.borrow_mut().push("remove");
            if !self.refuses {
                self.there.set(false);
            }
            !self.refuses
        }
    }

    #[test]
    fn the_task_is_made_and_removed_as_the_setting_changes() {
        let tasks = Made::default();
        assert!(settle(&tasks, belongs(Retention::Week, false)));
        assert!(settle(&tasks, belongs(Retention::Day, false)), "still there");
        assert!(!settle(&tasks, belongs(Retention::Always, false)), "Keep deletes nothing, so nothing is checked");
        assert!(!settle(&tasks, belongs(Retention::Always, false)));
        assert_eq!(*tasks.asked.borrow(), ["make", "remove"], "asked only when something changes");
    }

    #[test]
    fn someone_who_removed_the_check_is_not_given_it_again() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!removed_by_person(dir.path()));
        crate::settings::set_reminder(dir.path(), false).unwrap();
        crate::settings::set_preference(dir.path(), WANTED_KEY, serde_json::Value::Bool(false)).unwrap();
        assert!(removed_by_person(dir.path()));
        assert!(!crate::settings::reminder_on(dir.path()), "the other choices stay");
        assert!(!belongs(Retention::Week, removed_by_person(dir.path())));
        crate::settings::set_preference(dir.path(), WANTED_KEY, serde_json::Value::Bool(true)).unwrap();
        assert!(belongs(Retention::Week, removed_by_person(dir.path())));
    }

    #[test]
    fn a_refusal_is_not_taken_for_done() {
        let tasks = Made { refuses: true, ..Made::default() };
        assert!(!settle(&tasks, true));
        tasks.there.set(true);
        assert!(settle(&tasks, false), "still there");
    }

    #[test]
    fn removing_names_only_this_accounts_task() {
        assert_eq!(delete_args(&task_name("Sam")), "/Delete /F /TN \"Quire daily audio check (Sam)\"");
    }
}
