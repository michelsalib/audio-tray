//! Starting with Windows: a Task Scheduler task that runs Audio Tray as the user signs in.
//!
//! Not the Startup folder (nor the `Run` key): Explorer launches those itself, late, after its own
//! startup delay and in a queue with every other startup app, and the taskbar went most of a
//! minute without Audio Tray's strip. A logon task fires as the session starts, often before
//! Explorer is up; [`crate::taskbar::apply_at_startup`] waits for the taskbar from there.
//!
//! Per user and unelevated: the trigger and the principal name the user's own SID, which is what
//! lets a standard user register it, and the SID in its name keeps users apart (task names are
//! machine-wide). The installer turns it on or off (`--autostart on|off`); an install from before
//! left a Startup-folder shortcut, which [`migrate`] turns into the task.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// `CREATE_NO_WINDOW`: no console flashes for `schtasks`.
const NO_WINDOW: u32 = 0x0800_0000;

/// The task's name for the user `sid`.
fn task_name(sid: &str) -> String {
    format!("Audio Tray at sign-in ({sid})")
}

/// Turn starting at sign-in on (for this exe) or off.
pub fn set(on: bool) -> Result<()> {
    if on { register() } else { unregister() }
}

/// Register (or re-point) the task at the running exe.
fn register() -> Result<()> {
    let sid = user_sid()?;
    let exe = std::env::current_exe().context("locate the running exe")?;
    let xml = std::env::temp_dir().join("audio-tray-autostart.xml");
    // Task Scheduler reads its XML as UTF-16, as the encoding line says.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(task_xml(&sid, &exe).encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&xml, bytes).context("write the task's definition")?;
    let created = schtasks(&["/Create", "/F", "/TN", &task_name(&sid), "/XML", &xml.to_string_lossy()]);
    let _ = std::fs::remove_file(&xml);
    created?;
    println!("autostart: starts at sign-in ({})", exe.display());
    Ok(())
}

/// Remove the task, and any Startup-folder shortcut an older install left. Not there is fine.
fn unregister() -> Result<()> {
    if let Some(link) = startup_shortcut().filter(|l| l.exists()) {
        std::fs::remove_file(&link).with_context(|| format!("remove {}", link.display()))?;
    }
    let name = task_name(&user_sid()?);
    if schtasks(&["/Query", "/TN", &name]).is_ok() {
        schtasks(&["/Delete", "/F", "/TN", &name])?;
    }
    println!("autostart: no longer starts at sign-in");
    Ok(())
}

/// An install from before the logon task started Audio Tray from a Startup-folder shortcut, which
/// the in-app updater (it only replaces the exe) never removes: replace it with the task. Release
/// builds only, or a dev build would point the user's sign-in at `target\`.
pub fn migrate() {
    if cfg!(debug_assertions) {
        return;
    }
    let Some(link) = startup_shortcut().filter(|l| l.exists()) else { return };
    match register() {
        Ok(()) => match std::fs::remove_file(&link) {
            Ok(()) => println!("autostart: the Startup-folder shortcut is now a sign-in task"),
            Err(e) => eprintln!("autostart: could not remove {} ({e})", link.display()),
        },
        Err(e) => eprintln!("autostart: kept the Startup-folder shortcut, the task failed ({e:#})"),
    }
}

/// The shortcut the installer used to put in the user's Startup folder.
fn startup_shortcut() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup\Audio Tray.lnk"))
}

/// Run `schtasks` with `args`; an error carries what it said.
fn schtasks(args: &[&str]) -> Result<()> {
    let out = Command::new("schtasks.exe").args(args).creation_flags(NO_WINDOW).output().context("run schtasks")?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        bail!("schtasks {} failed: {}", args[0], said.trim());
    }
    Ok(())
}

/// The task: at `sid`'s sign-in, run `exe` as them, unelevated. Task Scheduler's defaults are for
/// batch jobs, so each is undone: below-normal priority (7; 4 is an app's normal), no start on
/// battery, killed after three days.
fn task_xml(sid: &str, exe: &Path) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let command = escape(&exe.to_string_lossy());
    let folder = escape(&exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Audio Tray as you sign in, before the taskbar shows. Disable this task, or reinstall without "Start automatically", to stop it.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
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
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <WorkingDirectory>{folder}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// The signed-in user's SID, as `S-1-5-21-…`.
fn user_sid() -> Result<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenUser,
        TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).context("open the process token")?;
        // u64s, so the TOKEN_USER read out of it is aligned.
        let mut buffer = vec![0u64; 64];
        let mut len = 0u32;
        let read = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &mut len);
        let _ = CloseHandle(token);
        read.context("read the token's user")?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let authority = (*GetSidIdentifierAuthority(sid)).Value.iter().fold(0u64, |a, b| a << 8 | *b as u64);
        let mut text = format!("S-1-{authority}");
        for i in 0..*GetSidSubAuthorityCount(sid) as u32 {
            text += &format!("-{}", *GetSidSubAuthority(sid, i));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_sid_is_the_users() {
        let sid = super::user_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"), "{sid}");
        assert!(sid.split('-').count() >= 4, "{sid}");
    }

    #[test]
    fn the_task_names_the_user_and_the_exe() {
        let xml = super::task_xml("S-1-5-21-1", std::path::Path::new(r"C:\A & B\audio-tray.exe"));
        assert!(xml.contains("<UserId>S-1-5-21-1</UserId>"));
        assert!(xml.contains(r"<Command>C:\A &amp; B\audio-tray.exe</Command>"));
        assert!(xml.contains(r"<WorkingDirectory>C:\A &amp; B</WorkingDirectory>"));
    }
}
