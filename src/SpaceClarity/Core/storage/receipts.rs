//! Account-scoped cleanup totals, deliberately omitting file names and paths.
use super::*;
use crate::Core::engine::{Change, Outcome};

const NAME: &str = "cleanups.axn2";
const KIND: &str = "spaceclarity/cleanup-history";
const MAX: usize = 500;
const LIMIT: usize = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub time: u64,
    pub command_line: bool,
    pub deleted: u64,
    pub freed: u64,
    pub recycled: u64,
    pub skipped: u64,
    pub handoffs: u64,
    pub actions: u64,
    pub kind: u8,
}

impl Record {
    pub fn new(result: &Outcome, command_line: bool) -> Self {
        let (kind, freed, affected) = match result.repacked {
            None => (0, result.bytes, result.permanently_removed_files()),
            Some(r) => match r.change {
                Change::Compressed => (1, r.bytes, r.files),
                Change::Linked => (2, r.bytes, r.files),
                Change::Unpacked => (3, 0, r.files),
            },
        };
        Self {
            time: crate::Core::now(),
            command_line,
            deleted: affected,
            freed,
            recycled: result.recycled_files,
            skipped: result.skipped,
            handoffs: result.handoffs,
            actions: result.system_actions,
            kind,
        }
    }
    /// Such as a cleanup that was stopped before the first file.
    pub fn nothing(&self) -> bool {
        self.deleted == 0 && self.recycled == 0 && self.handoffs == 0 && self.actions == 0
    }

    pub fn demo() -> Vec<Self> {
        let now = crate::Core::now();
        vec![
            Self {
                time: now.saturating_sub(86300),
                deleted: 458,
                freed: 2241000000,
                skipped: 3,
                ..Self::default()
            },
            Self {
                time: now.saturating_sub(212000),
                deleted: 157,
                freed: 529000000,
                command_line: true,
                ..Self::default()
            },
        ]
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    schema: u32,
    records: Vec<Record>,
}

fn load(dir: &Path) -> io::Result<Journal> {
    if held_back(dir, NAME)? {
        return Err(invalid("Pending cleanup history"));
    }
    match read_doc::<Journal>(&dir.join(NAME), KIND, LIMIT) {
        Ok(log)
            if log.schema == 1
                && log.records.len() <= MAX
                && log.records.iter().all(|r| r.kind <= 3) =>
        {
            Ok(log)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Journal {
            schema: 1,
            records: vec![],
        }),
        Err(e) => Err(e),
        _ => Err(invalid("Invalid cleanup history")),
    }
}
fn append(dir: &Path, record: Record) -> io::Result<()> {
    settings_transaction(dir, || {
        let mut log = load(dir)?;
        log.records.insert(0, record);
        log.records.truncate(MAX);
        atomic_write(&dir.join(NAME), &encode(&log, KIND, LIMIT)?, true)
    })
}
/// Add a finished cleanup to the history, unless it did nothing.
pub fn record(result: &Outcome, command_line: bool) -> io::Result<()> {
    let record = Record::new(result, command_line);
    if record.nothing() {
        return Ok(());
    }
    in_user_scope(|| append(&app_dir()?, record))
}
pub fn list() -> io::Result<Vec<Record>> {
    in_user_scope(|| Ok(load(&app_dir()?)?.records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_cleanup_that_did_something_is_listed() {
        let skipped = Outcome {
            skipped: 12,
            ..Default::default()
        };
        assert!(Record::new(&skipped, false).nothing());
        for result in [
            Outcome {
                removed: 1,
                ..Default::default()
            },
            Outcome {
                removed: 1,
                recycled_files: 1,
                ..Default::default()
            },
            Outcome {
                handoffs: 1,
                ..Default::default()
            },
            Outcome {
                system_actions: 1,
                ..Default::default()
            },
        ] {
            assert!(!Record::new(&result, true).nothing());
        }
    }

    #[test]
    fn logs_survive_reopening_without_counting_recycled_or_skipped_bytes() {
        let root = std::env::temp_dir().join(format!(
            "sc-cleanups-{}-{}",
            std::process::id(),
            crate::Core::now()
        ));
        fs::create_dir(&root).unwrap();
        let result = Outcome {
            bytes: 123,
            removed: 5,
            recycled_files: 2,
            recycled_bytes: 717,
            skipped: 1,
            ..Default::default()
        };
        let r = Record::new(&result, false);
        assert_eq!((r.deleted, r.freed, r.recycled, r.skipped), (3, 123, 2, 1));
        append(&root, r.clone()).unwrap();
        let cli = Record::new(&result, true);
        append(&root, cli.clone()).unwrap();
        assert_eq!(load(&root).unwrap().records, vec![cli, r]);
        let path = root.join(NAME);
        assert!(fs::read_to_string(&path).unwrap().starts_with("axondoc{"));
        fs::write(&path, "broken").unwrap();
        assert!(append(&root, Record::default()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "broken");
        fs::remove_dir_all(root).unwrap();
    }
}
