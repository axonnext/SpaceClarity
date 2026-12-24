//! Who owns the files and folders of a map. Windows is asked once a search
//! wants to know, and only once for each of them.
use super::Hit;
use crate::Core::{
    demo,
    platform::owner::{self, Account},
    spacemap::SpaceMap,
    threads::{self, Medium},
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

/// How many files a thread asks about before the number of threads can change.
const BATCH: usize = 32;

/// Nobody has asked yet.
const UNKNOWN: u32 = 0;
/// Windows doesn't tell.
const UNREADABLE: u32 = u32::MAX;

pub(super) struct Owners {
    demo: bool,
    /// The number of each one's account, counted from one.
    files: Vec<AtomicU32>,
    folders: Vec<AtomicU32>,
    accounts: RwLock<Accounts>,
}

#[derive(Default)]
struct Accounts {
    numbers: HashMap<Account, u32>,
    /// In small letters.
    names: Vec<String>,
}

impl Owners {
    pub(super) fn new(map: &SpaceMap, demo: bool) -> Self {
        let unknown = |count: usize| (0..count).map(|_| AtomicU32::new(UNKNOWN)).collect();
        Self {
            demo,
            files: unknown(map.largest.len()),
            folders: unknown(map.folders.len()),
            accounts: RwLock::default(),
        }
    }

    fn place(&self, hit: Hit) -> Option<&AtomicU32> {
        match hit {
            Hit::File(row) => self.files.get(row as usize),
            Hit::Folder(row) => self.folders.get(row as usize),
        }
    }

    /// Only keep what belongs to an account with this text in its name, which
    /// is in small letters. `false` if it was stopped.
    pub(super) fn keep(
        &self,
        map: &SpaceMap,
        hits: &mut Vec<Hit>,
        text: &str,
        stop: &AtomicBool,
    ) -> bool {
        self.ask(map, hits, stop);
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let accounts = self.accounts.read().unwrap_or_else(PoisonError::into_inner);
        let fits: Vec<_> = accounts
            .names
            .iter()
            .map(|name| name.contains(text))
            .collect();
        hits.retain(|&hit| {
            let account = self
                .place(hit)
                .map_or(UNKNOWN, |place| place.load(Ordering::Relaxed));
            account != UNKNOWN && account != UNREADABLE && fits[account as usize - 1]
        });
        true
    }

    /// Ask Windows about those that nobody has asked about yet. How many
    /// threads do that at once follows how fast the drive answers.
    fn ask(&self, map: &SpaceMap, hits: &[Hit], stop: &AtomicBool) {
        let mut new: Vec<(&str, &AtomicU32)> = hits
            .iter()
            .filter_map(|&hit| {
                let place = self.place(hit)?;
                let unknown = place.load(Ordering::Relaxed) == UNKNOWN;
                unknown.then_some((hit.of(map)?.0, place))
            })
            .collect();
        if new.is_empty() {
            return;
        }
        // Neighbours on the drive come one after the other.
        threads::sort(&mut new, |a, b| a.0.cmp(b.0));
        let medium = if self.demo {
            Medium::Memory
        } else {
            Medium::of(Path::new(&map.root))
        };
        let batches: Vec<_> = new.chunks(BATCH).collect();
        threads::map_lanes(
            vec![medium],
            batches.len(),
            |_| 0,
            |batch| {
                for &(path, place) in batches[batch] {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let account = self.look_up(path).unwrap_or(UNREADABLE);
                    place.store(account, Ordering::Relaxed);
                }
            },
        );
    }

    /// How many files and folders somebody has asked about.
    #[cfg(test)]
    pub(super) fn known(&self) -> usize {
        let places = self.files.iter().chain(&self.folders);
        places
            .filter(|place| place.load(Ordering::Relaxed) != UNKNOWN)
            .count()
    }

    fn look_up(&self, path: &str) -> Option<u32> {
        let account: Account = if self.demo {
            demo::owner(path).chars().map(u32::from).collect()
        } else {
            owner::owner(path)?
        };
        let known = self.accounts.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(&number) = known.numbers.get(&account) {
            return Some(number);
        }
        drop(known);
        // Windows may have to ask another computer for the name.
        let name = if self.demo {
            demo::owner(path).to_owned()
        } else {
            owner::account_name(&account)
        };
        let mut accounts = self
            .accounts
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(&number) = accounts.numbers.get(&account) {
            return Some(number);
        }
        accounts.names.push(name.to_lowercase());
        let number = accounts.names.len() as u32;
        accounts.numbers.insert(account, number);
        Some(number)
    }
}
