//! Installing and removing: the steps, their order, and what is undone when one
//! fails. The Windows calls behind the steps are elsewhere.

use std::path::Path;

pub const SERVICE: &str = "TetherWake";
pub const TITLE: &str = "Tether Wake";
pub const FOLDER: &str = "Tether Wake";
pub const PROGRAM: &str = "tether-wake.exe";
pub const PORT: u16 = 47830;
/// Tailscale's addresses, for the firewall.
const TAILSCALE: &str = "100.64.0.0/10";

/// An account of Windows with next to no rights.
pub const ACCOUNT: &str = r"NT AUTHORITY\LocalService";
pub const DESCRIPTION: &str = "Wakes the PC when your phone asks for it over Tailscale.";
/// All that is left of the account's privileges. Every program has this one: it lets
/// it pass through folders.
pub const PRIVILEGES: &str = "SeChangeNotifyPrivilege";
/// Milliseconds before each start after a crash; the last one repeats.
pub const RESTARTS: [u32; 3] = [5_000, 30_000, 60_000];

/// What did not work. The numbers are the exit codes of the part that runs as
/// administrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The person said no to Windows' question.
    Refused = 10,
    NotStarted,
    ThisIsThePc,
    Folder,
    Copy,
    Stop,
    Firewall,
    Service,
    Leaving,
    Start,
    Left,
    /// Windows would not limit where DLLs come from.
    Unsafe,
    /// The file for everybody knows no PC, so there is nothing to install.
    NoPc,
    /// The file itself cannot be read, or its end is not as it was made.
    Broken,
    Unknown,
}

impl Failure {
    pub const ALL: [Failure; 15] = [
        Failure::Refused,
        Failure::NotStarted,
        Failure::ThisIsThePc,
        Failure::Folder,
        Failure::Copy,
        Failure::Stop,
        Failure::Firewall,
        Failure::Service,
        Failure::Leaving,
        Failure::Start,
        Failure::Left,
        Failure::Unsafe,
        Failure::NoPc,
        Failure::Broken,
        Failure::Unknown,
    ];

    pub fn from_code(code: u32) -> Failure {
        Failure::ALL.into_iter().find(|f| *f as u32 == code).unwrap_or(Failure::Unknown)
    }
}

/// What is there of an install, whole or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traces {
    pub service: bool,
    pub rule: bool,
    pub folder: bool,
    /// The program itself, in its place or kept aside.
    pub program: bool,
}

impl Traces {
    pub fn any(self) -> bool {
        self != Traces::default()
    }
    pub fn whole(self) -> bool {
        self.service && self.rule && self.program
    }
}

/// The steps on a real computer.
pub trait Computer {
    fn is_the_pc(&mut self) -> bool;
    fn traces(&mut self) -> Traces;
    /// A service that was deleted while somebody still looked at it stays until they
    /// close it, or until a restart. Wait a little for that; false if it still stays.
    fn settled(&mut self) -> bool;
    /// Make the folder if it is missing, and write the new program beside the old one.
    /// An old one that is still kept aside from an earlier failure is brought back first.
    fn lay_down(&mut self) -> Result<(), Failure>;
    /// Stop the service, if there is one, and wait for it.
    fn stop(&mut self) -> Result<(), Failure>;
    /// Put the new program in place; the old one is kept aside.
    fn swap(&mut self) -> Result<(), Failure>;
    /// Bring the old program back.
    fn swap_back(&mut self) -> Result<(), Failure>;
    fn add_rule(&mut self) -> Result<(), Failure>;
    fn remove_rule(&mut self) -> Result<(), Failure>;
    /// Make the service, or set an older one right.
    fn add_service(&mut self) -> Result<(), Failure>;
    fn remove_service(&mut self) -> Result<(), Failure>;
    fn start(&mut self) -> Result<(), Failure>;
    /// Delete what was kept aside.
    fn tidy(&mut self);
    fn remove_files(&mut self) -> Result<(), Failure>;
}

/// Install, or update an older version. After a failure an older version is there as
/// before; without one, nothing is.
pub fn install(pc: &mut impl Computer) -> Result<(), Failure> {
    if pc.is_the_pc() {
        return Err(Failure::ThisIsThePc);
    }
    let settled = pc.settled();
    let before = pc.traces();
    let done = if settled { steps(pc) } else { Err(Failure::Leaving) };
    let Err(failure) = done else {
        pc.tidy();
        return Ok(());
    };
    // Leftovers of an install, or one whose service is going, are not worth bringing back.
    let undone = if before.service && before.program && failure != Failure::Leaving {
        bring_back(pc)
    } else {
        remove(pc).map_err(|_| Failure::Left)
    };
    match failure {
        // These two say all there is to say.
        Failure::Leaving | Failure::Folder => Err(failure),
        _ => undone.and(Err(failure)),
    }
}

/// Undo an update. Each step does its best, whatever became of the others.
fn bring_back(pc: &mut impl Computer) -> Result<(), Failure> {
    let _ = pc.stop();
    let program = pc.swap_back();
    let rest = [pc.add_rule(), pc.add_service(), pc.start()];
    if program.is_ok() {
        // Else the old program is still aside, and the only good one there is.
        pc.tidy();
    }
    if program.is_ok() && rest.iter().all(Result::is_ok) {
        Ok(())
    } else {
        Err(Failure::Left)
    }
}

fn steps(pc: &mut impl Computer) -> Result<(), Failure> {
    pc.lay_down()?;
    pc.stop()?;
    pc.swap()?;
    pc.add_rule()?;
    pc.add_service()?;
    pc.start()
}

/// Take everything away. One step that fails does not keep the others from trying.
pub fn remove(pc: &mut impl Computer) -> Result<(), Failure> {
    let done = [pc.stop(), pc.remove_service(), pc.remove_rule(), pc.remove_files()];
    done.into_iter().collect::<Result<Vec<()>, _>>().map(|_| ())
}

/// How Windows starts the service. Quoted, because the path has spaces.
pub fn command_line(program: &Path) -> String {
    format!("\"{}\" --service", program.display())
}

/// Arguments for `netsh` that let Tailscale in, to this program and port only.
pub fn add_rule(program: &Path) -> Vec<String> {
    let mut out: Vec<String> = ["advfirewall", "firewall", "add", "rule"].map(str::to_owned).into();
    out.push(format!("name={TITLE}"));
    out.push(format!("program={}", program.display()));
    out.extend(["dir=in", "action=allow", "enable=yes", "profile=any", "protocol=TCP"].map(str::to_owned));
    out.push(format!("localport={PORT}"));
    out.push(format!("localip={TAILSCALE}"));
    out.push(format!("remoteip={TAILSCALE}"));
    out
}

pub fn remove_rule() -> Vec<String> {
    let mut out: Vec<String> = ["advfirewall", "firewall", "delete", "rule"].map(str::to_owned).into();
    out.push(format!("name={TITLE}"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend computer that can fail at one step.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Pretend {
        /// 0 none, 1 old, 2 new.
        program: u8,
        aside: u8,
        waiting: bool,
        folder: bool,
        rule: bool,
        service: bool,
        running: bool,
        pc: bool,
        fails: Option<(&'static str, Failure)>,
        /// Steps that fail each time.
        broken: Vec<&'static str>,
        /// The service was deleted and goes soon (1), or only with a restart (2).
        leaving: u8,
    }

    impl Pretend {
        fn old() -> Pretend {
            Pretend { program: 1, folder: true, rule: true, service: true, running: true, ..Default::default() }
        }

        /// `fails` is once, so that undoing works.
        fn at(&mut self, step: &str) -> Result<(), Failure> {
            if self.broken.contains(&step) {
                return Err(Failure::Copy);
            }
            match self.fails {
                Some((name, failure)) if name == step => {
                    self.fails = None;
                    Err(failure)
                }
                _ => Ok(()),
            }
        }
    }

    impl Computer for Pretend {
        fn is_the_pc(&mut self) -> bool {
            self.pc
        }
        fn traces(&mut self) -> Traces {
            let program = self.program != 0 || self.aside != 0;
            Traces { service: self.service, rule: self.rule, folder: self.folder, program }
        }
        fn settled(&mut self) -> bool {
            if self.leaving == 1 {
                (self.leaving, self.service) = (0, false);
            }
            self.leaving == 0
        }
        fn lay_down(&mut self) -> Result<(), Failure> {
            self.folder = true;
            self.swap_back()?;
            self.at("lay_down")?;
            self.waiting = true;
            Ok(())
        }
        fn stop(&mut self) -> Result<(), Failure> {
            self.at("stop")?;
            self.running = false;
            Ok(())
        }
        fn swap(&mut self) -> Result<(), Failure> {
            self.aside = std::mem::take(&mut self.program);
            self.at("swap")?;
            self.waiting = false;
            self.program = 2;
            Ok(())
        }
        fn swap_back(&mut self) -> Result<(), Failure> {
            if self.aside != 0 {
                self.at("swap_back")?;
                self.program = std::mem::take(&mut self.aside);
            }
            Ok(())
        }
        fn add_rule(&mut self) -> Result<(), Failure> {
            self.rule = false;
            self.at("add_rule")?;
            self.rule = true;
            Ok(())
        }
        fn remove_rule(&mut self) -> Result<(), Failure> {
            self.at("remove_rule")?;
            self.rule = false;
            Ok(())
        }
        fn add_service(&mut self) -> Result<(), Failure> {
            if self.leaving != 0 {
                return Err(Failure::Leaving);
            }
            self.service = true;
            self.at("add_service")
        }
        fn remove_service(&mut self) -> Result<(), Failure> {
            // One that is leaving stays until the restart.
            self.service &= self.leaving != 0;
            Ok(())
        }
        fn start(&mut self) -> Result<(), Failure> {
            self.at("start")?;
            assert!(self.service && self.program != 0);
            self.running = true;
            Ok(())
        }
        fn tidy(&mut self) {
            self.waiting = false;
            self.aside = 0;
        }
        fn remove_files(&mut self) -> Result<(), Failure> {
            self.at("remove_files")?;
            (self.program, self.aside, self.waiting, self.folder) = (0, 0, false, false);
            Ok(())
        }
    }

    const STEPS: [(&str, Failure); 6] = [
        ("lay_down", Failure::Folder),
        ("stop", Failure::Stop),
        ("swap", Failure::Copy),
        ("add_rule", Failure::Firewall),
        ("add_service", Failure::Service),
        ("start", Failure::Start),
    ];

    #[test]
    fn installing_and_updating() {
        for mut computer in [Pretend::default(), Pretend::old()] {
            assert_eq!(install(&mut computer), Ok(()));
            assert_eq!(computer, Pretend { program: 2, ..Pretend::old() });
            assert_eq!(remove(&mut computer), Ok(()));
            assert_eq!(computer, Pretend::default());
        }
    }

    #[test]
    fn a_failure_leaves_nothing_half_made() {
        for before in [Pretend::default(), Pretend::old()] {
            for step in STEPS {
                let mut computer = Pretend { fails: Some(step), ..before.clone() };
                assert_eq!(install(&mut computer), Err(step.1), "{step:?}");
                assert_eq!(computer, before, "{step:?}");
            }
        }
    }

    /// Each part of an install that may be left, alone and some together.
    fn leftovers() -> [Pretend; 6] {
        let none = Pretend::default;
        [
            Pretend { service: true, ..none() },
            Pretend { rule: true, ..none() },
            Pretend { folder: true, ..none() },
            Pretend { folder: true, program: 1, ..none() },
            Pretend { folder: true, aside: 1, ..none() },
            Pretend { folder: true, program: 1, rule: true, ..none() },
        ]
    }

    #[test]
    fn whatever_is_left_can_be_removed_or_installed_over() {
        assert!(!Pretend::default().traces().any());
        for before in leftovers() {
            assert!(before.clone().traces().any() && !before.clone().traces().whole(), "{before:?}");
            let mut computer = before.clone();
            assert_eq!(remove(&mut computer), Ok(()));
            assert_eq!(computer, Pretend::default(), "{before:?}");
            let mut computer = before.clone();
            assert_eq!(install(&mut computer), Ok(()));
            assert_eq!(computer, Pretend { program: 2, ..Pretend::old() }, "{before:?}");
            // Installing over it fails: then the leftovers go too.
            for step in STEPS {
                let mut computer = Pretend { fails: Some(step), ..before.clone() };
                assert_eq!(install(&mut computer), Err(step.1), "{before:?} {step:?}");
                assert_eq!(computer, Pretend::default(), "{before:?} {step:?}");
            }
        }
    }

    #[test]
    fn a_service_that_windows_is_still_deleting() {
        // After a Remove with Services open, whatever else that left.
        for rest in [Pretend { running: false, ..Pretend::old() }, Pretend { service: true, ..Default::default() }] {
            let mut computer = Pretend { leaving: 1, ..rest.clone() };
            assert_eq!(install(&mut computer), Ok(()));
            assert_eq!(computer, Pretend { program: 2, ..Pretend::old() });

            let mut computer = Pretend { leaving: 2, ..rest };
            assert_eq!(install(&mut computer), Err(Failure::Leaving));
            // Only what goes with the restart.
            assert_eq!(computer, Pretend { service: true, leaving: 2, ..Default::default() });
        }
        // It is noticed only at the service itself.
        let mut computer = Pretend { fails: Some(("add_service", Failure::Leaving)), ..Pretend::old() };
        assert_eq!(install(&mut computer), Err(Failure::Leaving));
        assert_eq!(computer, Pretend::default());
    }

    #[test]
    fn the_old_program_is_never_lost() {
        for step in [("add_rule", Failure::Firewall), ("start", Failure::Start)] {
            let mut computer = Pretend { fails: Some(step), broken: vec!["swap_back"], ..Pretend::old() };
            assert_eq!(install(&mut computer), Err(Failure::Left));
            assert_eq!(computer.aside, 1);
            // The next try fails too, and still keeps it.
            assert!(install(&mut computer).is_err());
            assert_eq!(computer.aside, 1);
            // Once it can be brought back, a failing update ends with it.
            computer.broken.clear();
            computer.fails = Some(step);
            assert_eq!(install(&mut computer), Err(step.1));
            assert_eq!(computer, Pretend::old());
        }
    }

    #[test]
    fn a_new_install_that_cannot_be_taken_back_says_so() {
        let fails = Some(("start", Failure::Start));
        let mut computer = Pretend { fails, broken: vec!["remove_files"], ..Default::default() };
        assert_eq!(install(&mut computer), Err(Failure::Left));
        assert!(computer.traces().any());
    }

    #[test]
    fn removing_goes_on_after_a_failure() {
        let mut computer = Pretend { fails: Some(("remove_rule", Failure::Left)), ..Pretend::old() };
        assert_eq!(remove(&mut computer), Err(Failure::Left));
        assert_eq!(computer, Pretend { rule: true, ..Default::default() });
    }

    #[test]
    fn never_on_the_pc_itself() {
        let mut computer = Pretend { pc: true, ..Default::default() };
        assert_eq!(install(&mut computer), Err(Failure::ThisIsThePc));
        assert_eq!(computer, Pretend { pc: true, ..Default::default() });
    }

    #[test]
    fn the_rule_is_narrow() {
        let program = Path::new(r"C:\Program Files\Tether Wake\tether-wake.exe");
        let rule = add_rule(program);
        assert_eq!(
            rule,
            [
                "advfirewall",
                "firewall",
                "add",
                "rule",
                "name=Tether Wake",
                r"program=C:\Program Files\Tether Wake\tether-wake.exe",
                "dir=in",
                "action=allow",
                "enable=yes",
                "profile=any",
                "protocol=TCP",
                "localport=47830",
                "localip=100.64.0.0/10",
                "remoteip=100.64.0.0/10",
            ]
        );
        assert_eq!(remove_rule(), ["advfirewall", "firewall", "delete", "rule", "name=Tether Wake"]);
        assert_eq!(command_line(program), "\"C:\\Program Files\\Tether Wake\\tether-wake.exe\" --service");
    }

    #[test]
    fn exit_codes() {
        for failure in Failure::ALL {
            assert_eq!(Failure::from_code(failure as u32), failure);
        }
        for other in [0, 1, 5, 259, 0xC000_0005] {
            assert_eq!(Failure::from_code(other), Failure::Unknown);
        }
    }
}
