//! What a drive says about itself. NVMe drives have one table for this. Hard
//! disks and SSDs with a SATA cable have numbered attributes instead, and only
//! those are read that mean the same with every maker.
use serde::{Deserialize, Serialize};

/// The worst that a drive reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Verdict {
    /// It reports nothing, or its case doesn't pass that on.
    #[default]
    Unknown,
    Good,
    Hot,
    /// Damaged sectors have a replacement.
    Replaced,
    /// It has written as much as it was made for.
    Worn,
    /// Some data couldn't be read.
    Errors,
    /// Hardly anything is left to replace damaged blocks with.
    Spare,
    ReadOnly,
    Failing,
}

impl Verdict {
    /// Nothing known, good, a warning, or about to fail.
    pub(crate) fn level(self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Good => 1,
            Self::Hot | Self::Replaced | Self::Worn | Self::Errors => 2,
            Self::Spare | Self::ReadOnly | Self::Failing => 3,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self.level() {
            0 => "Not reported",
            1 => "Good",
            2 => "Warning",
            _ => "At risk",
        }
    }

    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::Unknown => "The drive or its USB case doesn’t say how it is.",
            Self::Good => "The drive reports no problems.",
            Self::Hot => "The drive is too hot. Give it more air.",
            Self::Replaced => "Damaged sectors were replaced. Keep a backup of your files.",
            Self::Worn => "The drive has written as much as it was made for. Keep a backup.",
            Self::Errors => "Some data couldn’t be read. Back up your files.",
            Self::Spare => "The drive has almost no spare blocks left. Back up your files now.",
            Self::ReadOnly => "The drive can only be read now. Back up your files.",
            Self::Failing => "The drive reports that it may fail soon. Back up your files now.",
        }
    }
}

/// What a drive is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    /// Windows can't tell, which happens with older USB cases.
    #[default]
    Unknown,
    Solid,
    /// A hard disk. Writing doesn't wear it out, but its sectors go bad.
    Disk,
}

/// How a drive is connected.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Bus {
    /// In a way that only memory chips use.
    Memory,
    /// Inside the PC, like a hard disk.
    Cable,
    Usb,
    Other,
}

/// What a drive is. `moves` says that it takes time to go to another place on
/// it, and `trims` that it wants to know which of its blocks are free.
#[cfg(any(windows, test))]
pub(super) fn kind(bus: Bus, moves: Option<bool>, trims: Option<bool>, model: &str) -> Kind {
    if bus == Bus::Memory {
        return Kind::Solid;
    }
    match (moves, trims) {
        (Some(true), _) => Kind::Disk,
        (Some(false), _) => Kind::Solid,
        _ if model.to_ascii_uppercase().contains("SSD") => Kind::Solid,
        // Some hard disks with a USB cable want to know that as well.
        (None, Some(true)) if bus != Bus::Usb => Kind::Solid,
        // An old hard disk doesn't say how fast it turns.
        (None, Some(false)) if bus == Bus::Cable => Kind::Disk,
        _ => Kind::Unknown,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Condition {
    pub(crate) verdict: Verdict,
    /// In degrees Celsius.
    pub(crate) temperature: Option<i32>,
    pub(crate) errors: Option<u64>,
    /// How long it has been on, and how often it was turned on.
    pub(crate) hours: Option<u64>,
    pub(crate) starts: Option<u64>,
    /// Spare blocks that are left, in percent.
    pub(crate) spare: Option<u8>,
    /// Sectors that were replaced, that wait for that, and that can't be read.
    pub(crate) replaced: Option<u64>,
    pub(crate) waiting: Option<u64>,
    pub(crate) unreadable: Option<u64>,
    pub(crate) read: Option<u64>,
}

/// What a drive has written in its life, and how much of its endurance that
/// is in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Endurance {
    pub(super) written: Option<u64>,
    pub(super) used: Option<u8>,
}

/// A temperature that a drive can have.
fn degrees(value: i32) -> Option<i32> {
    (1..=120).contains(&value).then_some(value)
}

fn wide(page: &[u8], at: usize) -> Option<u128> {
    Some(u128::from_le_bytes(page.get(at..at + 16)?.try_into().ok()?))
}

/// The table of an NVMe drive, log page 02h.
pub(super) fn nvme(page: &[u8]) -> Option<(Condition, Endurance)> {
    let page = page.get(..512)?;
    if page.iter().all(|&byte| byte == 0) {
        return None;
    }
    let number = |at| wide(page, at).and_then(|value| u64::try_from(value).ok());
    // Data is counted in thousands of 512 bytes.
    let data = |at| {
        let bytes = wide(page, at)?.checked_mul(512_000)?;
        u64::try_from(bytes).ok().filter(|&bytes| bytes > 0)
    };
    let (warning, spare, least, used) = (page[0], page[3], page[4], page[5]);
    let errors = number(160);
    let verdict = if warning & 0b11_0100 != 0 {
        Verdict::Failing
    } else if warning & 0b1000 != 0 {
        Verdict::ReadOnly
    } else if warning & 1 != 0 || spare < least {
        Verdict::Spare
    } else if errors.is_some_and(|errors| errors > 0) {
        Verdict::Errors
    } else if used >= 100 {
        Verdict::Worn
    } else if warning & 0b10 != 0 {
        Verdict::Hot
    } else {
        Verdict::Good
    };
    let kelvin = i32::from(u16::from_le_bytes([page[1], page[2]]));
    let condition = Condition {
        verdict,
        temperature: degrees(kelvin - 273),
        errors,
        hours: number(128),
        starts: number(112),
        spare: (spare <= 100).then_some(spare),
        read: data(32),
        ..Default::default()
    };
    let endurance = Endurance {
        written: data(48),
        used: Some(used),
    };
    Some((condition, endurance))
}

/// Where the first attribute is, the size of each, and how many there can be.
const FIRST: usize = 2;
const SIZE: usize = 12;
const MOST: usize = 30;

/// The attributes of a drive with a SATA cable: a number, a value that goes
/// down from 100 or more, and six bytes that each maker fills as it likes.
struct Attributes<'a>(&'a [u8]);

impl<'a> Attributes<'a> {
    /// Nearly every drive has some of these: read errors, replaced sectors,
    /// hours, starts, temperature, waiting sectors and cable errors.
    const USUAL: [u8; 8] = [1, 5, 9, 12, 190, 194, 197, 199];

    fn new(table: &'a [u8]) -> Option<Self> {
        let table = Self(table.get(..FIRST + SIZE * MOST)?);
        let known = |id: &u8| table.get(*id).is_some();
        (Self::USUAL.iter().filter(|id| known(id)).count() >= 3).then_some(table)
    }

    fn get(&self, id: u8) -> Option<&'a [u8]> {
        let (rows, _) = self.0[FIRST..].as_chunks::<SIZE>();
        rows.iter().find(|row| row[0] == id).map(|row| &row[..])
    }

    /// The part of the last six bytes that every maker uses for the number.
    fn count(&self, id: u8) -> Option<u64> {
        let row = self.get(id)?;
        Some(u32::from_le_bytes(row[5..9].try_into().ok()?).into())
    }

    /// All six bytes.
    fn long(&self, id: u8) -> Option<u64> {
        let row = self.get(id)?;
        let mut value = [0; 8];
        value[..6].copy_from_slice(&row[5..11]);
        Some(u64::from_le_bytes(value))
    }

    /// The value that goes down, in percent.
    fn left(&self, id: u8) -> Option<u8> {
        self.get(id).map(|row| row[3]).filter(|left| *left <= 100)
    }

    fn degrees(&self, id: u8) -> Option<i32> {
        self.get(id).and_then(|row| degrees(row[5].into()))
    }
}

/// How the makers of SSDs count what was written and what is left.
fn endurance(attributes: &Attributes, model: &str, kind: Kind, sector: u64) -> Endurance {
    // The attribute with the amount, its unit, and the attribute with what is
    // left in percent.
    let model = model.to_ascii_lowercase();
    let from = |names: &[&str]| names.iter().any(|name| model.starts_with(name));
    let (amount, unit, left) = if kind == Kind::Disk {
        (241, sector, None)
    } else if from(&["samsung"]) {
        (241, 512, Some(177))
    } else if from(&["crucial", "ct", "micron"]) {
        (246, 512, Some(202))
    } else if from(&["intel"]) {
        (241, 32 << 20, Some(233))
    } else {
        return Endurance::default();
    };
    // More than a drive can write in its time is another unit.
    let most = attributes
        .count(9)
        .map_or(0, |hours| (hours + 1) * 3600 * 600_000_000);
    Endurance {
        written: attributes
            .long(amount)
            .and_then(|count| count.checked_mul(unit))
            .filter(|bytes| (1..=most).contains(bytes)),
        used: left
            .and_then(|id| attributes.left(id))
            .map(|left| 100 - left),
    }
}

/// What Windows has read from a drive with a SATA cable. `failing` is what
/// the drive itself expects.
pub(super) fn ata(
    failing: bool,
    table: &[u8],
    model: &str,
    kind: Kind,
    sector: u64,
) -> Option<(Condition, Endurance)> {
    let Some(attributes) = Attributes::new(table) else {
        let condition = Condition {
            verdict: Verdict::Failing,
            ..Default::default()
        };
        // Some drives only tell that much.
        return failing.then(|| (condition, Endurance::default()));
    };
    let endurance = endurance(&attributes, model, kind, sector);
    let temperature = attributes.degrees(194).or_else(|| attributes.degrees(190));
    let (replaced, waiting) = (attributes.count(5), attributes.count(197));
    let unreadable = attributes.count(198);
    let errors = attributes.count(187).or(unreadable);
    let any = |count: Option<u64>| count.is_some_and(|count| count > 0);
    let limit = if kind == Kind::Disk { 60 } else { 70 };
    let verdict = if failing {
        Verdict::Failing
    } else if any(waiting) || any(unreadable) || any(errors) {
        Verdict::Errors
    } else if endurance.used.is_some_and(|used| used >= 100) {
        Verdict::Worn
    } else if any(replaced) {
        Verdict::Replaced
    } else if temperature.is_some_and(|degrees| degrees >= limit) {
        Verdict::Hot
    } else {
        Verdict::Good
    };
    let hours = attributes.count(9).filter(|&hours| hours < 400_000);
    let condition = Condition {
        verdict,
        temperature,
        errors,
        hours,
        starts: attributes.count(12),
        spare: None,
        replaced,
        waiting,
        unreadable,
        read: None,
    };
    Some((condition, endurance))
}

/// The answer to a question about the temperature alone: a header of 24
/// bytes, and 16 bytes for each sensor. The first sensor is the drive's own.
pub(super) fn temperature(answer: &[u8]) -> Option<i32> {
    let count = usize::from(u16::from_le_bytes(answer.get(12..14)?.try_into().ok()?));
    let (sensors, _) = answer.get(24..)?.as_chunks::<16>();
    let value = |sensor: &[u8; 16]| degrees(i16::from_le_bytes([sensor[2], sensor[3]]).into());
    sensors.iter().take(count).find_map(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hard_disk_is_told_from_an_ssd_as_far_as_windows_knows() {
        let (yes, no) = (Some(true), Some(false));
        for (bus, moves, trims, model, expected) in [
            (Bus::Memory, None, None, "Samsung 990", Kind::Solid),
            (Bus::Cable, yes, no, "ST4000DM004", Kind::Disk),
            // Newer hard disks can want to know which blocks are free.
            (Bus::Cable, yes, yes, "WDC WD40EZAZ", Kind::Disk),
            (Bus::Cable, no, yes, "CT1000MX500", Kind::Solid),
            (Bus::Cable, None, no, "MAXTOR STM3250310AS", Kind::Disk),
            (Bus::Cable, None, yes, "OCZ-VERTEX2", Kind::Solid),
            (Bus::Cable, None, no, "KINGSTON SSDNow", Kind::Solid),
            (Bus::Usb, no, yes, "Portable T7", Kind::Solid),
            (Bus::Usb, None, None, "Portable SSD", Kind::Solid),
            (Bus::Usb, None, yes, "My Passport 2626", Kind::Unknown),
            (Bus::Usb, None, no, "USB3.0 Case", Kind::Unknown),
            (Bus::Other, None, no, "Virtual Disk", Kind::Unknown),
            (Bus::Other, None, None, "Virtual Disk", Kind::Unknown),
        ] {
            assert!(kind(bus, moves, trims, model) == expected, "{model}");
        }
    }

    /// The table of a drive in good condition.
    fn page() -> Vec<u8> {
        let mut page = vec![0; 512];
        let mut put = |at: usize, value: u128| {
            page[at..at + 16].copy_from_slice(&value.to_le_bytes());
        };
        put(32, 200_000_000);
        put(48, 150_000_000);
        put(112, 1_830);
        put(128, 6_214);
        page[1..3].copy_from_slice(&314u16.to_le_bytes());
        (page[3], page[4], page[5]) = (100, 10, 14);
        page
    }

    #[test]
    fn an_nvme_drive_tells_everything_in_one_table() {
        let (condition, endurance) = nvme(&page()).unwrap();
        assert_eq!(condition.verdict, Verdict::Good);
        assert_eq!(
            (condition.temperature, condition.errors),
            (Some(41), Some(0))
        );
        assert_eq!(
            (condition.hours, condition.starts),
            (Some(6_214), Some(1_830))
        );
        assert_eq!(condition.spare, Some(100));
        assert_eq!(condition.read, Some(102_400_000_000_000));
        let expected = Endurance {
            written: Some(76_800_000_000_000),
            used: Some(14),
        };
        assert_eq!(endurance, expected);
        assert!(nvme(&page()[..511]).is_none() && nvme(&[0; 512]).is_none());
        let verdict = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut page = page();
            change(&mut page);
            nvme(&page).unwrap().0.verdict
        };
        assert_eq!(verdict(&|page| page[0] = 0b10), Verdict::Hot);
        assert_eq!(verdict(&|page| page[5] = 100), Verdict::Worn);
        assert_eq!(verdict(&|page| page[160] = 1), Verdict::Errors);
        assert_eq!(verdict(&|page| page[3] = 9), Verdict::Spare);
        assert_eq!(verdict(&|page| page[0] = 0b1001), Verdict::ReadOnly);
        assert_eq!(verdict(&|page| page[0] = 0b1111), Verdict::Failing);
        // A temperature in the wrong unit isn't one.
        let mut odd = page();
        odd[1..3].copy_from_slice(&41u16.to_le_bytes());
        assert_eq!(nvme(&odd).unwrap().0.temperature, None);
    }

    fn table(rows: &[(u8, u8, u64)]) -> Vec<u8> {
        let mut table = vec![0; 512];
        for (row, &(id, left, count)) in rows.iter().enumerate() {
            let at = FIRST + row * SIZE;
            (table[at], table[at + 3]) = (id, left);
            table[at + 5..at + 11].copy_from_slice(&count.to_le_bytes()[..6]);
        }
        table
    }

    /// A hard disk. The upper bytes of the hours and of the temperature hold
    /// something else on many of them.
    fn disk(replaced: u64, waiting: u64, unreadable: u64) -> Vec<u8> {
        table(&[
            (1, 117, 0x0D00_1234),
            (5, 100, replaced),
            (9, 72, 0x1234_0000_6000 | 0x400),
            (12, 100, 812),
            (187, 100, 0),
            (194, 38, 0x000D_0011_0026),
            (197, 100, waiting),
            (198, 100, unreadable),
            (199, 200, 3),
            (241, 100, 40_000_000_000),
        ])
    }

    #[test]
    fn a_hard_disk_counts_its_damaged_sectors() {
        let read = |failing, table: &[u8]| ata(failing, table, "ST4000DM004", Kind::Disk, 512);
        let (condition, endurance) = read(false, &disk(0, 0, 0)).unwrap();
        assert_eq!(condition.verdict, Verdict::Good);
        assert_eq!(condition.temperature, Some(38));
        assert_eq!(
            (condition.hours, condition.starts),
            (Some(0x6400), Some(812))
        );
        assert_eq!((condition.replaced, condition.waiting), (Some(0), Some(0)));
        assert_eq!((condition.unreadable, condition.errors), (Some(0), Some(0)));
        assert_eq!((condition.spare, condition.read), (None, None));
        assert_eq!(endurance.written, Some(20_480_000_000_000));
        assert_eq!(endurance.used, None);
        let verdict = |failing, table: &[u8]| read(failing, table).unwrap().0.verdict;
        assert_eq!(verdict(false, &disk(8, 0, 0)), Verdict::Replaced);
        assert_eq!(verdict(false, &disk(8, 1, 0)), Verdict::Errors);
        assert_eq!(verdict(false, &disk(0, 0, 2)), Verdict::Errors);
        assert_eq!(verdict(true, &disk(0, 0, 0)), Verdict::Failing);
        // It may only tell that it is about to fail.
        assert_eq!(verdict(true, &[0; 512]), Verdict::Failing);
        assert!(read(false, &[0; 512]).is_none() && read(false, &[1; 300]).is_none());
        // Two numbers that happen to be there are no table.
        assert!(read(false, &table(&[(5, 1, 1), (9, 1, 1)])).is_none());
        let hot = table(&[(5, 100, 0), (9, 100, 10), (194, 40, 61)]);
        assert_eq!(verdict(false, &hot), Verdict::Hot);
        let ssd = ata(false, &hot, "Some SSD", Kind::Solid, 512).unwrap().0;
        assert_eq!((ssd.verdict, ssd.temperature), (Verdict::Good, Some(61)));
    }

    #[test]
    fn only_known_makers_of_ssds_tell_their_endurance() {
        let table = |id, count, wear| {
            table(&[
                (5, 100, 0),
                (9, 99, 5_000),
                (12, 99, 400),
                (wear, 93, 71),
                (190, 66, 34),
                (id, 99, count),
            ])
        };
        let read = |table: &[u8], model| ata(false, table, model, Kind::Solid, 4096).unwrap();
        let (condition, endurance) = read(&table(241, 30_000_000_000, 177), "Samsung SSD 870");
        assert_eq!(
            (condition.verdict, condition.temperature),
            (Verdict::Good, Some(34))
        );
        assert_eq!(endurance.written, Some(15_360_000_000_000));
        assert_eq!(endurance.used, Some(7));
        let (_, endurance) = read(&table(246, 30_000_000_000, 202), "CT1000MX500SSD1");
        assert_eq!(endurance.written, Some(15_360_000_000_000));
        assert_eq!(endurance.used, Some(7));
        let (_, endurance) = read(&table(241, 30_000_000_000, 177), "Other SSD");
        assert_eq!(endurance, Endurance::default());
        // More than it can have written means that the unit is another one.
        let (_, endurance) = read(&table(241, 1 << 47, 177), "Samsung SSD 870");
        assert_eq!(endurance.written, None);
    }

    #[test]
    fn a_temperature_alone_comes_from_the_first_sensor_that_has_one() {
        let answer = |values: &[i16]| {
            let mut answer = vec![0; 24 + 16 * values.len()];
            answer[12..14].copy_from_slice(&(values.len() as u16).to_le_bytes());
            for (sensor, value) in values.iter().enumerate() {
                let at = 24 + 16 * sensor + 2;
                answer[at..at + 2].copy_from_slice(&value.to_le_bytes());
            }
            answer
        };
        assert_eq!(temperature(&answer(&[36, 50])), Some(36));
        assert_eq!(temperature(&answer(&[i16::MIN, 50])), Some(50));
        assert_eq!(temperature(&answer(&[])), None);
        assert_eq!(temperature(&answer(&[36])[..30]), None);
        assert_eq!(temperature(&[0; 10]), None);
    }
}
