//! The earlier app's daily Windows task, pointed at this app (AE6). The earlier app registered
//! "Quire daily audio check (<account>)" to start its program with `--retention-sweep`, and
//! pointed it again at its own program whenever that moved. Copies installed under the earlier
//! name "Quire" lived in another folder, which the installer now removes (windows/hooks.nsh), so a
//! task made there would start a program that is gone. At start, a shipped Windows build looks at
//! the task and, only when it exists and starts another program, defines it again for this one.
//! It never makes the task where there is none, and never removes it. Checked by hand on Windows.

use super::headless::FLAG;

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

/// At start: the task, if there is one, starts this program
#[cfg(windows)]
pub fn repoint_at_start() {
    let _ = std::thread::Builder::new().name("audio-check-task".into()).spawn(|| {
        let Some(exe) = std::env::current_exe().ok().map(|p| dunce::simplified(&p).to_string_lossy().into_owned()) else {
            return;
        };
        let name = task_name(&std::env::var("USERNAME").unwrap_or_default());
        let found = schtasks(&query_args(&name));
        if !needs_repointing(found.as_deref(), &exe) {
            return;
        }
        let file = std::env::temp_dir().join(format!("chatterleaf-task-{}.xml", std::process::id()));
        let done = std::fs::write(&file, file_bytes(&definition(&exe))).is_ok() && schtasks(&create_args(&name, &file)).is_some();
        let _ = std::fs::remove_file(&file);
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
}
