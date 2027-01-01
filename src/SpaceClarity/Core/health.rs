//! Local, per-physical-device write observations, and what each drive says
//! about its condition. SMART counters survive reboots. Disk performance
//! counters require two readings from one boot. No process inventory,
//! background service, telemetry or network access.
use serde::{Deserialize, Serialize};
mod condition;
pub(crate) use condition::{Condition, Kind, Verdict};
const DAY: u64 = 86400;
const MAX_DEVICES: usize = 16;
const MAX_SAMPLES: usize = 224;
const TB: u64 = 1_000_000_000_000;
pub(crate) const MAX_TBW: u32 = 1_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Device {
    pub id: String,
    pub label: String,
    pub tbw: u32,
    #[serde(default)]
    pub kind: Kind,
    /// As of the last reading for which the drive was awake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    samples: Vec<Counter>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Counter {
    at: u64,
    written: u64,
    // Zero means persistent SMART data. Otherwise this is the boot timestamp.
    boot: u64,
    used: Option<u8>,
}
pub(crate) struct Reading {
    pub last: u64,
    pub lifetime: Option<u64>,
    pub used: Option<u8>,
    pub windows: [Option<u64>; 3],
    pub coverage: u64,
    pub days: Option<f64>,
}
impl Device {
    fn sample(&mut self, c: Counter) {
        if let Some(last) = self.samples.last_mut() {
            if c.at < last.at {
                return;
            }
            if c.at == last.at {
                *last = c;
                return;
            }
        }
        self.samples.push(c);
    }
    pub(crate) fn count(&self) -> usize {
        self.samples.len()
    }
    /// Whether this drive has the volume with that letter. The label begins
    /// with all of them.
    pub(crate) fn holds(&self, letter: char) -> bool {
        let letters = self.label.split("   ·   ").next().unwrap_or_default();
        let mut letters = letters.split(' ').filter_map(|name| name.strip_suffix(':'));
        letters.any(|name| name.eq_ignore_ascii_case(letter.encode_utf8(&mut [0; 4])))
    }
    pub(crate) fn latest(&self) -> u64 {
        self.samples.last().map_or(0, |c| c.at)
    }
    pub fn summary(&self, now: u64) -> Option<Reading> {
        let last = self.samples.last()?;
        let mut windows = [None; 3];
        let mut coverage = 0u64;
        let today = crate::Core::storage::local_day(now);
        for pair in self.samples.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            // Never count a counter reset or switch between different sources.
            if (a.boot == 0) != (b.boot == 0)
                || a.boot.abs_diff(b.boot) > 5
                || b.at <= a.at
                || b.at > now
                || a.at < now.saturating_sub(30 * DAY)
            {
                continue;
            }
            let Some(change) = b.written.checked_sub(a.written) else {
                continue;
            };
            coverage = coverage.saturating_add(b.at - a.at);
            let inside = [
                crate::Core::storage::local_day(a.at) == today
                    && crate::Core::storage::local_day(b.at) == today,
                a.at >= now.saturating_sub(7 * DAY),
                true,
            ];
            for (slot, include) in windows.iter_mut().zip(inside) {
                if include {
                    let sum: &mut u64 = slot.get_or_insert(0);
                    *sum = sum.saturating_add(change);
                }
            }
        }
        let lifetime = (last.boot == 0).then_some(last.written);
        let remaining = lifetime.and_then(|written| {
            if self.tbw > 0 {
                Some((u64::from(self.tbw) * TB).saturating_sub(written) as f64)
            } else {
                last.used.filter(|&wear| wear > 0).map(|wear| {
                    written as f64 * f64::from(100u8.saturating_sub(wear)) / f64::from(wear)
                })
            }
        });
        let days = windows[2]
            .filter(|&bytes| bytes > 0 && coverage >= DAY)
            .zip(remaining)
            .map(|(bytes, left)| left * coverage as f64 / (bytes as f64 * DAY as f64));
        Some(Reading {
            last: last.at,
            lifetime,
            used: last.used,
            windows,
            coverage,
            days,
        })
    }
}

pub(crate) fn valid(disks: &[Device]) -> bool {
    disks.len() <= MAX_DEVICES
        && disks.iter().all(|d| {
            d.id.len() == 16
                && d.id.bytes().all(|b| b.is_ascii_hexdigit())
                && d.label.len() <= 180
                && !d.label.chars().any(char::is_control)
                && d.tbw <= MAX_TBW
                && d.samples.len() <= MAX_SAMPLES
                && d.samples.windows(2).all(|w| w[0].at < w[1].at)
        })
}
pub(crate) fn merge(disks: &mut Vec<Device>, samples: Vec<Device>) {
    for mut reading in samples {
        if let Some(current) = disks.iter_mut().find(|d| d.id == reading.id) {
            if let Some(c) = reading.samples.pop() {
                current.label = reading.label;
                if reading.kind != Kind::Unknown {
                    current.kind = reading.kind;
                }
                current.sample(c);
                // A drive that is asleep says nothing.
                current.condition = reading.condition.or(current.condition.take());
            }
        } else {
            disks.push(reading);
        }
    }
    disks.sort_by_key(|d| (std::cmp::Reverse(d.latest()), d.label.clone()));
    disks.truncate(MAX_DEVICES);
}

pub(crate) fn prune(disks: &mut Vec<Device>, since: u64, now: u64) {
    let since = since.max(now.saturating_sub(30 * DAY));
    for d in disks.iter_mut() {
        d.samples.retain(|s| (since..=now).contains(&s.at));
        // Keep the first and last samples of each part of a day from one
        // source. Preserve reboot boundaries and monotonic-counter breaks.
        let mut kept = Vec::<Counter>::new();
        for c in d.samples.drain(..) {
            let n = kept.len();
            if n >= 2
                && kept[n - 2].at / DAY == c.at / DAY
                && kept[n - 2..].iter().all(|v| v.boot.abs_diff(c.boot) <= 5)
                && kept[n - 2].written <= kept[n - 1].written
                && kept[n - 1].written <= c.written
                && crate::Core::storage::local_day(kept[n - 2].at)
                    == crate::Core::storage::local_day(c.at)
                && c.at.saturating_add(DAY) < now
            {
                kept.pop();
            }
            kept.push(c);
        }
        kept.drain(..kept.len().saturating_sub(MAX_SAMPLES));
        d.samples = kept;
    }
    disks.retain(|d| !d.samples.is_empty());
}

pub(crate) fn demo(now: u64) -> Vec<Device> {
    let mut disks = Vec::new();
    let ssd = Condition {
        verdict: Verdict::Good,
        temperature: Some(41),
        errors: Some(0),
        hours: Some(6_214),
        starts: Some(1_830),
        spare: Some(100),
        read: Some(102 * TB),
        ..Default::default()
    };
    let disk = Condition {
        verdict: Verdict::Replaced,
        temperature: Some(36),
        errors: Some(0),
        hours: Some(21_460),
        starts: Some(2_907),
        replaced: Some(8),
        waiting: Some(0),
        unreadable: Some(0),
        ..Default::default()
    };
    for (i, (label, tbw, baseline, step, condition)) in [
        ("C:   ·   NVMe SSD", 600, 84 * TB, 24_300_000_000, ssd),
        ("D:   ·   Hard Disk", 0, 23 * TB, 9_400_000_000, disk),
    ]
    .into_iter()
    .enumerate()
    {
        let mut d = Device {
            id: format!("{:016x}", i + 1),
            label: label.into(),
            tbw,
            kind: if i == 0 { Kind::Solid } else { Kind::Disk },
            condition: Some(condition),
            samples: vec![],
        };
        for hours in (0..=30 * 24).rev().step_by(6) {
            d.sample(Counter {
                at: now.saturating_sub(hours * 3600),
                written: baseline - hours * step / 24,
                boot: 0,
                used: (i == 0).then_some(14),
            });
        }
        disks.push(d);
    }
    disks
}

#[cfg(not(windows))]
pub(crate) fn sample(_: u64) -> Vec<Device> {
    Vec::new()
}

#[cfg(any(windows, test))]
fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
/// The table in the answer of an NVMe drive.
#[cfg(any(windows, test))]
fn nvme(buffer: &[u8]) -> Option<&[u8]> {
    // STORAGE_PROTOCOL_DATA_DESCRIPTOR and its protocol-specific offset.
    if word(buffer, 0)? != 48
        || word(buffer, 4)? != 48
        || word(buffer, 8)? != 3
        || word(buffer, 12)? != 2
        || word(buffer, 16)? != 2
    {
        return None;
    }
    let offset = word(buffer, 24)? as usize;
    let length = word(buffer, 28)? as usize;
    if offset < 40 || length < 512 {
        return None;
    }
    let start = 8usize.checked_add(offset)?;
    buffer.get(start..start.checked_add(length)?)
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        collections::BTreeMap,
        fs::{File, OpenOptions},
        mem::offset_of,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        ptr::null_mut,
    };
    use windows_sys::Win32::{
        Storage::FileSystem::{
            BusTypeAta, BusTypeMmc, BusTypeNvme, BusTypeRAID, BusTypeSata, BusTypeSd, BusTypeUfs,
            BusTypeUsb, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        },
        System::{
            IO::DeviceIoControl, Ioctl::*, Power::GetDevicePowerState,
            SystemInformation::GetTickCount64,
        },
    };
    // Decode native data only after validating the returned buffer length.
    // These compile-time checks cover the protocol offsets shared by Linux
    // fixture tests and the real Windows query.
    const _: () = {
        assert!(size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() == 48);
        assert!(size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() == 40);
        assert!(offset_of!(STORAGE_PROTOCOL_DATA_DESCRIPTOR, ProtocolSpecificData) == 8);
        assert!(offset_of!(STORAGE_PROTOCOL_SPECIFIC_DATA, ProtocolDataOffset) == 16);
        assert!(offset_of!(STORAGE_PROTOCOL_SPECIFIC_DATA, ProtocolDataLength) == 20);
        assert!(offset_of!(DISK_PERFORMANCE, BytesWritten) == 8);
        assert!(offset_of!(STORAGE_PREDICT_FAILURE, VendorSpecific) == 4);
        assert!(size_of::<STORAGE_PREDICT_FAILURE>() == 516);
        assert!(offset_of!(STORAGE_TEMPERATURE_DATA_DESCRIPTOR, InfoCount) == 12);
        assert!(offset_of!(STORAGE_TEMPERATURE_DATA_DESCRIPTOR, TemperatureInfo) == 24);
        assert!(size_of::<STORAGE_TEMPERATURE_INFO>() == 16);
    };
    fn open(name: String) -> Option<File> {
        OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(name)
            .ok()
    }
    fn query(file: &File, code: u32, input: &[u8], capacity: usize) -> Option<Vec<u8>> {
        let mut output = vec![0u8; capacity];
        let mut read = 0;
        // SAFETY: synchronous call on a live handle. Drivers write only to
        // the output slice. No untrusted bytes are interpreted as Rust types.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                code,
                if input.is_empty() {
                    std::ptr::null()
                } else {
                    input.as_ptr().cast()
                },
                input.len() as u32,
                if capacity == 0 {
                    null_mut()
                } else {
                    output.as_mut_ptr().cast()
                },
                capacity as u32,
                &mut read,
                null_mut(),
            )
        };
        if ok == 0 || read as usize > capacity {
            return None;
        }
        output.truncate(read as usize);
        Some(output)
    }
    /// A question about one property of a drive.
    fn property(file: &File, id: i32, capacity: usize) -> Option<Vec<u8>> {
        let mut question = [0u8; 12];
        question[..4].copy_from_slice(&id.to_le_bytes());
        query(file, IOCTL_STORAGE_QUERY_PROPERTY, &question, capacity)
    }

    /// Whether a drive is awake. Asking a hard disk for its condition would
    /// start its motor.
    fn awake(file: &File) -> bool {
        let mut on = 1;
        // SAFETY: the handle is open, and Windows writes one number.
        let known = unsafe { GetDevicePowerState(file.as_raw_handle(), &mut on) } != 0;
        !known || on != 0
    }

    /// What a drive is, from what Windows knows without asking the drive.
    fn kind(file: &File, bus: Option<u32>, model: &str) -> Kind {
        #[allow(non_upper_case_globals)]
        let bus = match bus.map_or(0, |bus| bus as i32) {
            BusTypeNvme | BusTypeSd | BusTypeMmc | BusTypeUfs => condition::Bus::Memory,
            BusTypeAta | BusTypeSata => condition::Bus::Cable,
            BusTypeUsb => condition::Bus::Usb,
            _ => condition::Bus::Other,
        };
        // The answers have one byte for a yes or a no.
        let says = |id| property(file, id, 12).and_then(|answer| Some(*answer.get(8)? != 0));
        let moves = says(StorageDeviceSeekPenaltyProperty);
        condition::kind(bus, moves, says(StorageDeviceTrimProperty), model)
    }

    fn condition(
        file: &File,
        bus: Option<u32>,
        model: &str,
        kind: Kind,
    ) -> Option<(Condition, condition::Endurance)> {
        // Windows shows an NVMe drive behind some controllers as a RAID.
        let nvme = [BusTypeNvme, BusTypeRAID].map(|bus| bus as u32);
        if bus.is_some_and(|bus| nvme.contains(&bus))
            && let Some(found) = table(file)
        {
            return Some(found);
        }
        let sector = property(file, StorageAccessAlignmentProperty, 64)
            .and_then(|answer| {
                let at = offset_of!(STORAGE_ACCESS_ALIGNMENT_DESCRIPTOR, BytesPerLogicalSector);
                word(&answer, at)
            })
            .filter(|bytes| matches!(bytes, 512 | 4096));
        let size = size_of::<STORAGE_PREDICT_FAILURE>();
        let found = query(file, IOCTL_STORAGE_PREDICT_FAILURE, &[], size).and_then(|answer| {
            let failing = word(&answer, 0)? != 0;
            let sector = u64::from(sector.unwrap_or(512));
            condition::ata(failing, answer.get(4..)?, model, kind, sector)
        });
        let temperature = || {
            let answer = property(file, StorageDeviceTemperatureProperty, 1024)?;
            condition::temperature(&answer)
        };
        match found {
            Some((mut condition, endurance)) => {
                condition.temperature = condition.temperature.or_else(temperature);
                Some((condition, endurance))
            }
            // Nothing but this is known about the others.
            None => {
                let condition = Condition {
                    temperature: temperature(),
                    ..Default::default()
                };
                Some((condition, Default::default()))
            }
        }
    }

    fn table(file: &File) -> Option<(Condition, condition::Endurance)> {
        for property in [
            StorageDeviceProtocolSpecificProperty,
            StorageAdapterProtocolSpecificProperty,
        ] {
            let mut q = vec![0u8; 48 + 512];
            for (i, v) in [
                property,
                PropertyStandardQuery,
                ProtocolTypeNvme,
                NVMeDataTypeLogPage,
                2,
                0,
                40,
                512,
            ]
            .into_iter()
            .enumerate()
            {
                q[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(found) = query(file, IOCTL_STORAGE_QUERY_PROPERTY, &q, q.len())
                .and_then(|answer| condition::nvme(nvme(&answer)?))
            {
                return Some(found);
            }
        }
        None
    }
    fn performance(file: &File, at: u64) -> Option<Counter> {
        let answer = query(
            file,
            IOCTL_DISK_PERFORMANCE,
            &[],
            size_of::<DISK_PERFORMANCE>(),
        )?;
        // Release exactly the performance-counter reference we acquired.
        let _ = query(file, IOCTL_DISK_PERFORMANCE_OFF, &[], 0);
        let offset = offset_of!(DISK_PERFORMANCE, BytesWritten);
        let written = i64::from_le_bytes(answer.get(offset..offset + 8)?.try_into().ok()?);
        let boot = at.saturating_sub(unsafe { GetTickCount64() } / 1000).max(1);
        Some(Counter {
            at,
            written: written.try_into().ok()?,
            boot,
            used: None,
        })
    }
    fn text(d: &[u8], field: usize) -> Option<String> {
        let offset = word(d, field)? as usize;
        if offset < 36 {
            return None;
        }
        let tail = d.get(offset..)?;
        let count = tail.iter().position(|&b| b == 0)?;
        let value = std::str::from_utf8(tail.get(..count.min(100))?)
            .ok()?
            .trim();
        (!value.is_empty() && value.is_ascii() && !value.chars().any(char::is_control))
            .then(|| value.to_owned())
    }
    pub(super) fn read(at: u64) -> Vec<Device> {
        let mut volumes = BTreeMap::<u32, Vec<String>>::new();
        for root in crate::Core::platform::drives() {
            let Some(letter) = root
                .to_string_lossy()
                .chars()
                .next()
                .filter(|c| c.is_ascii_alphabetic())
            else {
                continue;
            };
            let wide = [letter as u16, 58, 92, 0];
            if unsafe { GetDriveTypeW(wide.as_ptr()) } != 3 {
                continue;
            }
            let Some(handle) = open(format!(r"\\.\{letter}:")) else {
                continue;
            };
            let Some(num) = query(
                &handle,
                IOCTL_STORAGE_GET_DEVICE_NUMBER,
                &[],
                size_of::<STORAGE_DEVICE_NUMBER>(),
            )
            .and_then(|d| word(&d, offset_of!(STORAGE_DEVICE_NUMBER, DeviceNumber))) else {
                continue;
            };
            if num < 4096 {
                volumes.entry(num).or_default().push(format!("{letter}:"));
            }
        }
        let mut result = Vec::new();
        for (n, letters) in volumes.into_iter().take(MAX_DEVICES) {
            let Some(disk) = open(format!(r"\\.\PhysicalDrive{n}")) else {
                continue;
            };
            let Some(descriptor) = query(&disk, IOCTL_STORAGE_QUERY_PROPERTY, &[0u8; 12], 4096)
            else {
                continue;
            };
            let model = text(
                &descriptor,
                offset_of!(STORAGE_DEVICE_DESCRIPTOR, ProductIdOffset),
            )
            .unwrap_or_else(|| format!("Disk {n}"));
            // Keep a stable disambiguator without storing hardware serials.
            // No identity means no safe comparison after drive replacement.
            let Some(serial) = text(
                &descriptor,
                offset_of!(STORAGE_DEVICE_DESCRIPTOR, SerialNumberOffset),
            ) else {
                continue;
            };
            let tag = model
                .bytes()
                .chain([0])
                .chain(serial.bytes())
                .fold(0xcbf29ce484222325u64, |hash, b| {
                    (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
                });
            let id = format!("{tag:016x}");
            let bus = word(&descriptor, offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType));
            let kind = kind(&disk, bus, &model);
            let read = || condition(&disk, bus, &model, kind);
            let found = awake(&disk).then(read).flatten();
            let (condition, endurance) = match found {
                Some((condition, endurance)) => (Some(condition), endurance),
                None => Default::default(),
            };
            let smart = endurance.written.map(|written| Counter {
                at,
                written,
                boot: 0,
                used: endurance.used,
            });
            let Some(c) = smart.or_else(|| performance(&disk, at)) else {
                continue;
            };
            result.push(Device {
                id,
                label: format!("{}   ·   {model}", letters.join(" ")),
                tbw: 0,
                kind,
                condition,
                samples: vec![c],
            });
        }
        result
    }
}
#[cfg(windows)]
pub(crate) fn sample(at: u64) -> Vec<Device> {
    windows::read(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device() -> Device {
        Device {
            id: "5555444433332222".into(),
            label: "C:".into(),
            tbw: 600,
            kind: Kind::Solid,
            condition: None,
            samples: vec![],
        }
    }
    #[test]
    fn smart_offsets_length_and_high_words_are_checked() {
        let mut page = vec![0u8; 560];
        for (field, value) in [
            (0, 48u32),
            (4, 48),
            (8, 3),
            (12, 2),
            (16, 2),
            (24, 40),
            (28, 512),
        ] {
            page[field..field + 4].copy_from_slice(&value.to_le_bytes());
        }
        let read = |page: &[u8]| Some(condition::nvme(nvme(page)?)?.1);
        assert!(read(&page).is_none());
        page[53] = 18;
        assert_eq!(read(&page).unwrap().written, None);
        page[96..112].copy_from_slice(&12345678u128.to_le_bytes());
        let result = read(&page).unwrap();
        assert_eq!(result.written, Some(12345678 * 512_000u64));
        assert_eq!(result.used, Some(18));
        assert!(read(&page[..559]).is_none());
        page[111] = 42;
        assert_eq!(read(&page).unwrap().written, None);
        page[111] = 0;
        page[24] = 39;
        assert!(read(&page).is_none());
        page[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&page).is_none());
    }
    #[test]
    fn a_drive_is_known_by_every_letter_it_has() {
        let mut d = device();
        d.label = "C: E:   ·   Samsung SSD D: 990".into();
        assert!(d.holds('C') && d.holds('e') && !d.holds('D'));
        d.label = "Disk 3".into();
        assert!(!d.holds('D'));
    }
    #[test]
    fn a_drive_that_is_asleep_keeps_its_last_condition() {
        let reading = |at, condition| {
            let mut d = device();
            d.condition = condition;
            d.sample(Counter {
                at,
                written: at,
                boot: 7,
                used: None,
            });
            vec![d]
        };
        let warm = Condition {
            verdict: Verdict::Good,
            temperature: Some(38),
            ..Default::default()
        };
        let mut disks = reading(10, None);
        merge(&mut disks, reading(20, Some(warm.clone())));
        assert_eq!(disks[0].condition, Some(warm.clone()));
        merge(&mut disks, reading(30, None));
        assert_eq!((disks[0].count(), &disks[0].condition), (3, &Some(warm)));
        let cold = Condition::default();
        merge(&mut disks, reading(40, Some(cold.clone())));
        assert_eq!(disks[0].condition, Some(cold));
    }
    #[test]
    fn only_comparable_intervals_enter_totals_and_endurance() {
        let mut d = device();
        let now = 100 * DAY;
        for ago in [31u64, 30, 10, 7, 1, 0] {
            d.sample(Counter {
                at: now - ago * DAY,
                written: (100 - ago) * TB,
                boot: 0,
                used: Some(10),
            });
        }
        let summary = d.summary(now).unwrap();
        assert_eq!(summary.windows[1..], [Some(7 * TB), Some(30 * TB)]);
        assert_eq!(summary.coverage, 30 * DAY);
        assert_eq!(summary.days, Some(500.));
        d.tbw = 0;
        assert_eq!(d.summary(now).unwrap().days, Some(900.));
        let mut os = device();
        for (t, written, boot) in [
            (0, 0, 1),
            (10, 12, 1),
            (20, 99, 20),
            (30, 2, 20),
            (40, 4, 20),
        ] {
            os.sample(Counter {
                at: now + t,
                written,
                boot,
                used: None,
            });
        }
        let summary = os.summary(now + 40).unwrap();
        assert_eq!(summary.windows[2], Some(14));
        assert_eq!(summary.coverage, 20);
        assert_eq!(summary.lifetime, None);
        assert_eq!(summary.days, None);
        // A transition to a lifetime counter must not add all lifetime writes to today.
        os.sample(Counter {
            at: now + 45,
            written: 2 * TB,
            boot: 0,
            used: Some(0),
        });
        assert_eq!(os.summary(now + 45).unwrap().windows[2], Some(14));
    }
    #[test]
    fn intervals_crossing_midnight_or_a_rolling_boundary_are_not_apportioned() {
        let mut d = device();
        let midnight = (100 * DAY..102 * DAY)
            .find(|&s| crate::Core::storage::local_day(s) != crate::Core::storage::local_day(s - 1))
            .unwrap();
        let now = midnight + 3600;
        for (at, written) in [
            (now - 30 * DAY - 1, 1),
            (now - 7 * DAY - 1, 100),
            (midnight - 1, 200),
            (midnight + 1, 300),
            (now, 350),
        ] {
            d.sample(Counter {
                at,
                written,
                boot: 0,
                used: Some(3),
            });
        }
        let reading = d.summary(now).unwrap();
        assert_eq!(reading.windows, [Some(50), Some(150), Some(250)]);
        assert_eq!(reading.coverage, 7 * DAY + 1);
    }
    #[test]
    fn writes_follow_the_physical_device_not_the_drive_letter() {
        let mut d = device();
        d.sample(Counter {
            at: DAY,
            written: 100,
            boot: 0,
            used: Some(0),
        });
        let mut series = vec![d.clone()];
        let mut moved = device();
        moved.tbw = 0;
        moved.label = "G:".into();
        moved.sample(Counter {
            at: DAY + 1,
            written: 110,
            boot: 0,
            used: Some(0),
        });
        merge(&mut series, vec![moved]);
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].label, "G:");
        assert_eq!(series[0].tbw, 600);
        assert_eq!(series[0].summary(DAY + 1).unwrap().windows[2], Some(10));
        d.id = "1111222233334444".into();
        merge(&mut series, vec![d]);
        assert_eq!(series.len(), 2);
        assert!(valid(&series));
        prune(&mut series, DAY + 1, DAY + 2);
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].count(), 1);
    }
}
