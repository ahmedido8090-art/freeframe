//! Start with Windows. A sign-in task runs at once, while entries under the Run
//! key wait their turn behind every other startup program, often for minutes.
//! The Run key is still used where a task cannot be created.

use std::os::windows::process::CommandExt;
use std::path::Path;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::*;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE: PCWSTR = w!("Freeframe");

pub fn enabled() -> bool {
    task_exists(&task_name()) || run_entry()
}

pub fn set(on: bool) -> Result<(), String> {
    let name = task_name();
    if !on {
        if task_exists(&name) {
            schtasks(&["/delete", "/tn", &name, "/f"])?;
        }
        return remove_run_entry();
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    match create_task(&name, &exe) {
        Ok(()) => remove_run_entry(),
        Err(_) => add_run_entry(&exe),
    }
}

/// Points startup at this copy, and moves an old Run entry over to the task.
/// An entry the user switched off in Task Manager is left alone.
pub fn refresh() {
    if enabled() && !(run_entry() && switched_off()) {
        let _ = set(true);
    }
}

/// One task per Windows account, as task names are shared by the whole PC.
fn task_name() -> String {
    format!("Freeframe ({})", std::env::var("USERNAME").unwrap_or_default())
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("no SystemRoot")?;
    let out = std::process::Command::new(Path::new(&root).join("System32\\schtasks.exe"))
        .args(args)
        .creation_flags(0x0800_0000) // no console window
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn task_exists(name: &str) -> bool {
    schtasks(&["/query", "/tn", name]).is_ok()
}

fn create_task(name: &str, exe: &Path) -> Result<(), String> {
    let user = format!(
        "{}\\{}",
        std::env::var("USERDOMAIN").map_err(|e| e.to_string())?,
        std::env::var("USERNAME").map_err(|e| e.to_string())?
    );
    // the task file is read as UTF-16
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(task_xml(&user, &exe.display().to_string()).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let file = std::env::temp_dir().join(format!("freeframe-task-{}.xml", std::process::id()));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let result = schtasks(&["/create", "/tn", name, "/xml", &file.display().to_string(), "/f"]);
    let _ = std::fs::remove_file(&file);
    result
}

/// The defaults would give a below-normal priority, stop the program after
/// three days and not start it on battery, so each of those is set here.
fn task_xml(user: &str, exe: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (user, exe) = (escape(user), escape(exe));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger><UserId>{user}</UserId></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--hidden</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn run_entry() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

/// Task Manager records a switched-off entry as an odd first byte.
fn switched_off() -> bool {
    let mut data = [0u8; 16];
    let mut size = data.len() as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, APPROVED_KEY, VALUE, RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr() as *mut _), Some(&mut size))
    };
    read.is_ok() && data[0] & 1 == 1
}

fn add_run_entry(exe: &Path) -> Result<(), String> {
    let value: Vec<u16> = format!("\"{}\" --hidden", exe.display()).encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE, REG_SZ.0, Some(value.as_ptr() as *const _), (value.len() * 2) as u32) }
        .ok()
        .map_err(|e| e.to_string())
}

fn remove_run_entry() -> Result<(), String> {
    if !run_entry() {
        return Ok(());
    }
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) }.ok().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates a real task under a throwaway name, so it only runs on request.
    #[test]
    #[ignore]
    fn windows_accepts_the_task() {
        let name = "Freeframe test task";
        create_task(name, Path::new("C:\\Windows\\System32\\where.exe")).unwrap();
        assert!(task_exists(name));
        schtasks(&["/delete", "/tn", name, "/f"]).unwrap();
        assert!(!task_exists(name));
    }
}
