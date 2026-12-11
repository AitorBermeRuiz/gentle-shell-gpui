//! The machine's power state, so animated theme backdrops can do less when
//! it matters: on battery, and in Low Power Mode or battery saver.

/// How the machine is powered now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Power {
    /// Plugged in, or unknown.
    #[default]
    Plugged,
    /// Running on its battery.
    Battery,
    /// The person asked to save power: Low Power Mode (macOS), battery saver
    /// (Windows) or the power-saver profile (Linux).
    Saving,
}

/// The power state now. Cheap enough to poll every few seconds.
pub fn current() -> Power {
    imp::current()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Power;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        /// Seconds of battery left, -2 (`kIOPSTimeRemainingUnlimited`) on
        /// external power, -1 while it's still estimating.
        fn IOPSGetTimeRemainingEstimate() -> f64;
    }

    pub fn current() -> Power {
        if objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled() {
            return Power::Saving;
        }
        // SAFETY: a plain IOKit query with no arguments or ownership.
        let remaining = unsafe { IOPSGetTimeRemainingEstimate() };
        if remaining == -2. {
            Power::Plugged
        } else {
            Power::Battery
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Power;
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    pub fn current() -> Power {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: `status` is a valid, writable SYSTEM_POWER_STATUS.
        if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
            return Power::Plugged;
        }
        match (status.SystemStatusFlag, status.ACLineStatus) {
            (1, _) => Power::Saving,
            (_, 0) => Power::Battery,
            _ => Power::Plugged,
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    use super::Power;
    use std::path::Path;

    pub fn current() -> Power {
        current_in(Path::new("/sys"))
    }

    /// The firmware's power-saver profile (what GNOME and KDE's power
    /// profiles set) means saving power; a battery that's discharging means
    /// no mains power. `sys` is the root sysfs is mounted at, so a test can
    /// point it at a fixture.
    pub(super) fn current_in(sys: &Path) -> Power {
        let profile = std::fs::read_to_string(sys.join("firmware/acpi/platform_profile"));
        if profile.is_ok_and(|p| p.trim() == "low-power") {
            return Power::Saving;
        }
        let Ok(supplies) = std::fs::read_dir(sys.join("class/power_supply")) else {
            return Power::Plugged;
        };
        let read = |dir: &Path, file: &str| {
            std::fs::read_to_string(dir.join(file)).map(|s| s.trim().to_string())
        };
        let discharging = supplies.flatten().any(|supply| {
            let dir = supply.path();
            read(&dir, "type").is_ok_and(|t| t == "Battery")
                && read(&dir, "status").is_ok_and(|s| s == "Discharging")
                && is_system(&dir)
        });
        if discharging {
            Power::Battery
        } else {
            Power::Plugged
        }
    }

    /// Whether the supply in `dir` belongs to the machine. sysfs exposes a
    /// `scope` only for drivers that declare one: `Device` for a peripheral's
    /// cell (a wireless mouse's, charging or not) and `System` for the
    /// machine's. A battery whose driver declares no scope has no `scope`
    /// file, and on most laptops that is the machine's own.
    fn is_system(dir: &Path) -> bool {
        match std::fs::read_to_string(dir.join("scope")) {
            Ok(scope) => scope.trim() == "System",
            Err(_) => true,
        }
    }
}

#[cfg(all(test, not(any(target_os = "macos", windows))))]
mod tests {
    use super::Power;
    use super::imp::current_in;
    use crate::TestDir;
    use std::path::Path;

    /// One power supply in the fixture's sysfs, with these files in it.
    fn supply(sys: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = sys.join("class/power_supply").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, body) in files {
            std::fs::write(dir.join(file), body).unwrap();
        }
    }

    /// A wireless mouse's own cell, charging on its cable, is not the machine
    /// running on its battery.
    #[test]
    fn a_peripheral_battery_is_not_the_machine_on_battery() {
        let scratch = TestDir::new();
        let sys = &scratch.0;
        supply(
            sys,
            "BAT0",
            &[("type", "Battery"), ("status", "Full"), ("scope", "System")],
        );
        supply(
            sys,
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("scope", "Device"),
            ],
        );
        assert_eq!(current_in(sys), Power::Plugged);
    }

    #[test]
    fn the_systems_own_battery_still_reads_as_running_on_battery() {
        let scratch = TestDir::new();
        let sys = &scratch.0;
        supply(
            sys,
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("scope", "System"),
            ],
        );
        assert_eq!(current_in(sys), Power::Battery);
    }

    /// sysfs gives a battery no `scope` file when its driver declares none,
    /// and those are the machine's own on most laptops.
    #[test]
    fn a_battery_without_a_scope_file_is_the_machines_own() {
        let scratch = TestDir::new();
        let sys = &scratch.0;
        supply(
            sys,
            "BAT0",
            &[("type", "Battery"), ("status", "Discharging")],
        );
        assert_eq!(current_in(sys), Power::Battery);
    }

    #[test]
    fn the_power_saver_profile_still_reads_as_saving() {
        let scratch = TestDir::new();
        let sys = &scratch.0;
        let profile = sys.join("firmware/acpi/platform_profile");
        std::fs::create_dir_all(profile.parent().unwrap()).unwrap();
        std::fs::write(&profile, "low-power\n").unwrap();
        assert_eq!(current_in(sys), Power::Saving);
    }
}
