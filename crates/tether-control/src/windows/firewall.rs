//! The Windows Firewall rules the phone link needs: incoming and this program only;
//! from the same network on private networks, or from Tailscale to Tailscale.
//!
//! Reading needs no rights. Changing needs administrator rights, so Windows asks
//! the person each time; nothing here is done unless they pressed a button for it.

use std::path::Path;
use std::time::Duration;

use windows::core::BSTR;
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_PROFILE2_PRIVATE, NET_FW_RULE_DIR_IN,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, COINIT_MULTITHREADED};

use super::com::Com;
pub use super::elevate::Error;
use super::elevate::{elevated, system_folder};
use crate::rules::{self, AWAY_RULE, RULE};

const PATIENCE: Duration = Duration::from_secs(60);

/// Is there a rule of ours that lets this program be reached on private networks?
pub fn allows(exe: &Path) -> bool {
    has(RULE, exe)
}

/// Is the rule for Tailscale there too? Installs from before 0.10.0 lack it.
pub fn allows_away(exe: &Path) -> bool {
    has(AWAY_RULE, exe)
}

fn has(name: &str, exe: &Path) -> bool {
    let _com = Com::new(COINIT_MULTITHREADED);
    let read = || -> windows::core::Result<bool> {
        // SAFETY: plain COM reads.
        unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)?;
            let rule = policy.Rules()?.Item(&BSTR::from(name))?;
            let program = String::try_from(rule.ApplicationName()?).unwrap_or_default();
            Ok(program.to_lowercase() == exe.to_string_lossy().to_lowercase()
                && rule.Enabled()?.as_bool()
                && rule.Action()? == NET_FW_ACTION_ALLOW
                && rule.Direction()? == NET_FW_RULE_DIR_IN
                && rule.Profiles()? & NET_FW_PROFILE2_PRIVATE.0 != 0)
        }
    };
    read().unwrap_or(false)
}

/// Add the rules for this program. Older rules of this program,
/// including a "block" one made by Windows' own pop-up, are removed first.
pub fn add(exe: &Path) -> Result<(), Error> {
    let system = system_folder()?;
    let arguments = rules::add_arguments(&system.join("netsh.exe"), exe).ok_or(Error::Failed)?;
    let code = elevated(&system.join("cmd.exe"), &arguments, PATIENCE)?;
    if code == 0 && allows(exe) {
        log::info!("firewall: rule added");
        Ok(())
    } else {
        log::warn!("firewall: rule not added, code {code}");
        Err(Error::Failed)
    }
}

/// Remove the rules with our name.
pub fn remove() -> Result<(), Error> {
    let system = system_folder()?;
    let arguments = rules::remove_arguments(&system.join("netsh.exe")).ok_or(Error::Failed)?;
    let code = elevated(&system.join("cmd.exe"), &arguments, PATIENCE)?;
    if code == 0 {
        log::info!("firewall: rule removed");
        Ok(())
    } else {
        Err(Error::Failed)
    }
}
