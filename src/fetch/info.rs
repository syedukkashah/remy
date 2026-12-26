//! What `fetch` shows about the computer. Everything comes straight from Windows, without
//! starting other programs, so it takes no time.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

/// The type of a drive that is built in.
const DRIVE_FIXED: u32 = 3;

#[derive(Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub text: String,
    /// How full it is, from 0 to 1, for things that can be full.
    pub part: Option<f32>,
}

/// Every item that the settings can name.
pub const ITEMS: [&str; 20] = [
    "name", "user", "host", "os", "kernel", "uptime", "shell", "terminal", "cpu", "gpu", "ram",
    "swap", "drives", "display", "battery", "folder", "date", "time", "scoop", "locale",
];

/// The rows for one item. Empty if the computer doesn't have it.
pub fn rows(item: &str) -> Vec<Row> {
    let label = item.to_uppercase();
    let text = |text: Option<String>| -> Vec<Row> {
        text.into_iter()
            .filter(|text| !text.is_empty())
            .map(|text| Row {
                label: label.clone(),
                text,
                part: None,
            })
            .collect()
    };
    let amount = |used: u64, total: u64, before: &str| {
        (total > 0).then(|| Row {
            label: label.clone(),
            text: format!("{before}{} / {}", size(used), size(total)),
            part: Some(used as f32 / total as f32),
        })
    };
    match item {
        "name" => text(full_name().or_else(user)),
        "user" => text(user()),
        "host" => text(host()),
        "os" => text(os()),
        "kernel" => text(kernel()),
        // SAFETY: no conditions.
        "uptime" => text(Some(duration(unsafe { GetTickCount64() } / 1000))),
        "shell" => text(Some(format!("remy {}", env!("CARGO_PKG_VERSION")))),
        "terminal" => text(Some(terminal().into())),
        "cpu" => text(cpu()),
        "gpu" => gpus()
            .into_iter()
            .flat_map(|name| text(Some(name)))
            .collect(),
        "ram" => {
            let memory = memory();
            let used = memory.ullTotalPhys - memory.ullAvailPhys;
            amount(used, memory.ullTotalPhys, "").into_iter().collect()
        }
        "swap" => {
            // Windows counts the memory itself too.
            let memory = memory();
            let total = memory.ullTotalPageFile.saturating_sub(memory.ullTotalPhys);
            let free = memory.ullAvailPageFile.saturating_sub(memory.ullAvailPhys);
            let used = total.saturating_sub(free);
            amount(used, total, "").into_iter().collect()
        }
        "drives" => drives()
            .into_iter()
            .filter_map(|(name, used, total)| amount(used, total, &format!("{name} ")))
            .map(|row| Row {
                label: "DRIVE".into(),
                ..row
            })
            .collect(),
        "display" => text(display()),
        "battery" => battery(label).into_iter().collect(),
        "folder" => text(
            std::env::current_dir()
                .ok()
                .map(|folder| folder.display().to_string()),
        ),
        "date" => {
            let now = now();
            text(Some(format!(
                "{} {:04}-{:02}-{:02}",
                DAYS[usize::from(now.wDayOfWeek) % 7],
                now.wYear,
                now.wMonth,
                now.wDay
            )))
        }
        "time" => {
            let now = now();
            text(Some(format!(
                "{:02}:{:02}:{:02}",
                now.wHour, now.wMinute, now.wSecond
            )))
        }
        "scoop" => text(scoop_apps().map(|count| format!("{count} apps"))),
        "locale" => text(
            text_value(
                r"SYSTEM\CurrentControlSet\Control\Nls\Language",
                "InstallLanguage",
            )
            .and_then(|language| {
                text_value(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
                    &language,
                )
                .or_else(|| std::env::var("LANG").ok())
            }),
        ),
        _ => Vec::new(),
    }
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// The person's name, as on the sign-in screen. None if the account has only a short name.
fn full_name() -> Option<String> {
    let mut name = [0_u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: `length` is the room in `name`.
    let found = unsafe { GetUserNameExW(NameDisplay, name.as_mut_ptr(), &mut length) };
    let name = String::from_utf16_lossy(name.get(..length as usize)?);
    let name = name.trim();
    (found && !name.is_empty()).then(|| name.to_owned())
}

/// The name of the account.
pub fn user() -> Option<String> {
    std::env::var("USERNAME").ok()
}

/// Seconds since midnight, to tell the time of day.
pub fn hour() -> u16 {
    now().wHour
}

fn now() -> SYSTEMTIME {
    // SAFETY: all zeros is a valid value, and the call fills it in.
    unsafe {
        let mut now = std::mem::zeroed();
        GetLocalTime(&mut now);
        now
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn value(key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut data = vec![0_u8; 1024];
    let mut length = data.len() as u32;
    // SAFETY: the strings end in a zero, and `length` is the room in `data`.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut length,
        )
    };
    data.truncate(length as usize);
    (status == 0).then_some(data)
}

fn text_value(key: &str, name: &str) -> Option<String> {
    let data = value(key, name)?;
    let units: Vec<u16> = data
        .as_chunks()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&units);
    // Some makers pad their names.
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

fn os() -> Option<String> {
    let mut name = text_value(WINDOWS, "ProductName")?;
    // Windows 11 still calls itself 10 here.
    let build: u32 = text_value(WINDOWS, "CurrentBuildNumber")?.parse().ok()?;
    if build >= 22000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    let version = text_value(WINDOWS, "DisplayVersion").unwrap_or_default();
    Some(format!("{name} {version}").trim_end().into())
}

fn kernel() -> Option<String> {
    let build = text_value(WINDOWS, "CurrentBuildNumber")?;
    let revision = value(WINDOWS, "UBR")?;
    let revision = u32::from_le_bytes(revision.get(..4)?.try_into().ok()?);
    Some(format!("10.0.{build}.{revision}"))
}

fn host() -> Option<String> {
    let bios = r"HARDWARE\DESCRIPTION\System\BIOS";
    let maker = text_value(bios, "SystemManufacturer").unwrap_or_default();
    let name = text_value(bios, "SystemProductName")?;
    if name.to_lowercase().starts_with(&maker.to_lowercase()) {
        return Some(name);
    }
    Some(format!("{maker} {name}"))
}

fn terminal() -> &'static str {
    let is_set = |name| std::env::var_os(name).is_some();
    if is_set("REMY_WINDOW_DIR") {
        "remy window"
    } else if is_set("WT_SESSION") {
        "Windows Terminal"
    } else if std::env::var("TERM_PROGRAM").is_ok_and(|name| name == "vscode") {
        "VS Code"
    } else {
        "console"
    }
}

fn cpu() -> Option<String> {
    let key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    let name = text_value(key, "ProcessorNameString")?;
    // "with Radeon Graphics" and "@ 2.60GHz" say nothing about the processor.
    let name = name.split(" with ").next()?.split(" @ ").next()?;
    let name = name.replace("(R)", "").replace("(TM)", "");
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let speed = value(key, "~MHz")
        .and_then(|data| Some(u32::from_le_bytes(data.get(..4)?.try_into().ok()?)))
        .map(|speed| format!(" @ {:.2} GHz", f64::from(speed) / 1000.0));
    Some(format!("{name} ({threads}T){}", speed.unwrap_or_default()))
}

fn gpus() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for index in 0..10 {
        // The class of display adapters.
        let key = format!(
            r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{index:04}"
        );
        let Some(name) = text_value(&key, "DriverDesc") else {
            continue;
        };
        // Virtual screens have no memory of their own.
        let memory = value(&key, "HardwareInformation.qwMemorySize")
            .and_then(|data| Some(u64::from_le_bytes(data.get(..8)?.try_into().ok()?)));
        let Some(memory) = memory.filter(|memory| *memory > 0) else {
            continue;
        };
        let name = name.replace("(R)", "").replace("(TM)", "");
        let text = format!("{name} // {}", size(memory));
        if !names.contains(&text) {
            names.push(text);
        }
    }
    names
}

fn memory() -> MEMORYSTATUSEX {
    // SAFETY: all zeros is a valid value, and the call needs to know its size.
    unsafe {
        let mut memory: MEMORYSTATUSEX = std::mem::zeroed();
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut memory);
        memory
    }
}

/// Name, used bytes and all bytes.
fn drives() -> Vec<(String, u64, u64)> {
    // SAFETY: no conditions.
    let present = unsafe { GetLogicalDrives() };
    (0..26_u8)
        .filter(|index| present & (1 << index) != 0)
        .filter_map(|index| {
            let name = format!("{}:", char::from(b'A' + index));
            let path = wide(&format!("{name}\\"));
            let (mut total, mut free) = (0, 0);
            // SAFETY: `path` ends in a zero. Network drives are skipped, since they can be slow.
            let is_read = unsafe {
                GetDriveTypeW(path.as_ptr()) == DRIVE_FIXED
                    && GetDiskFreeSpaceExW(path.as_ptr(), null_mut(), &mut total, &mut free) != 0
            };
            is_read.then_some((name, total - free, total))
        })
        .collect()
}

fn display() -> Option<String> {
    // SAFETY: all zeros is a valid value, and the call needs to know its size.
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut mode) != 0).then(|| {
            format!(
                "{}x{} @ {} Hz",
                mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency
            )
        })
    }
}

fn battery(label: String) -> Option<Row> {
    // SAFETY: all zeros is a valid value, and the call fills it in.
    let power = unsafe {
        let mut power: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (GetSystemPowerStatus(&mut power) != 0).then_some(power)?
    };
    // 255 is unknown, which is also what computers without one say.
    (power.BatteryLifePercent <= 100).then(|| Row {
        label,
        text: if power.ACLineStatus == 1 {
            "plugged in"
        } else {
            "on battery"
        }
        .into(),
        part: Some(f32::from(power.BatteryLifePercent) / 100.0),
    })
}

fn scoop_apps() -> Option<usize> {
    let apps = std::env::home_dir()?.join("scoop").join("apps");
    Some(std::fs::read_dir(apps).ok()?.count())
}

fn size(bytes: u64) -> String {
    let gib = bytes as f64 / f64::from(1 << 30);
    if gib < 1.0 {
        format!("{:.0} MiB", gib * 1024.0)
    } else {
        format!("{gib:.2} GiB")
    }
}

fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    let parts = [
        (minutes / 1440, "day"),
        (minutes / 60 % 24, "hour"),
        (minutes % 60, "min"),
    ];
    let shown: Vec<String> = parts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, unit)| format!("{count} {unit}{}", if count == 1 { "" } else { "s" }))
        .collect();
    if shown.is_empty() {
        return "just started".into();
    }
    shown.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_windows_has_these() {
        for item in [
            "os", "kernel", "uptime", "cpu", "ram", "drives", "date", "time",
        ] {
            assert!(!rows(item).is_empty(), "{item}");
        }
        assert!(rows("nonsense").is_empty());
    }

    #[test]
    fn formats_amounts() {
        assert_eq!(size(512 << 20), "512 MiB");
        assert_eq!(size(3 << 29), "1.50 GiB");
        assert_eq!(duration(30), "just started");
        assert_eq!(duration(90_060), "1 day, 1 hour, 1 min");
    }
}
