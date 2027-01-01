//! A bounded second index for mapped subfolders. Never open a historical path.
//! A missing child means zero only under a fully represented parent.
use super::*;
use std::collections::{BTreeSet, HashMap};
const MAX_FRAMES: usize = 128;
const MAX_NODES: usize = 8192;
const MAX_TEXT: usize = 768 * 1024;
const FRAME_NODES: usize = 2048;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Branch {
    pub path: String,
    pub bytes: u64,
    pub complete: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Frame {
    pub at: u64,
    pub root: String,
    pub nodes: Vec<Branch>,
}
fn parent(path: &str) -> &str {
    path.rsplit_once(['\\', '/']).map_or("", |p| p.0)
}
fn key(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

impl Frame {
    // A bounded ranking by size keeps the largest children and, on ties,
    // parents before descendants. Keep the same top level as Rewind.
    pub(super) fn collect(map: &SpaceMap, rows: &[Reading]) -> Self {
        let mut ranked = BTreeSet::new();
        let mut lengths = 0;
        let mut nodes: Vec<_> = rows
            .iter()
            .map(|r| Branch {
                path: r.path.clone(),
                bytes: r.bytes,
                complete: true,
            })
            .collect();
        let roots: HashSet<_> = rows.iter().map(|r| r.path.as_str()).collect();
        let prefix = map.root.trim_end_matches(['\\', '/']);
        for f in &map.folders {
            if f.path.len() > 768 || !bounded(&f.path, "") {
                continue;
            }
            let Some(tail) = f
                .path
                .strip_prefix(prefix)
                .and_then(|s| s.strip_prefix(['\\', '/']))
            else {
                continue;
            };
            let Some((top, _)) = tail.split_once(['\\', '/']) else {
                continue;
            };
            if !roots.contains(&f.path[..prefix.len() + 1 + top.len()]) {
                continue;
            }
            if ranked.insert((std::cmp::Reverse(f.bytes), f.path.as_str())) {
                lengths += f.path.len();
                while ranked.len() + nodes.len() > FRAME_NODES || lengths > 160 * 1024 {
                    if let Some((_, s)) = ranked.pop_last() {
                        lengths -= s.len();
                    } else {
                        break;
                    }
                }
            }
        }
        nodes.extend(ranked.into_iter().map(|(n, p)| Branch {
            path: p.to_owned(),
            bytes: n.0,
            complete: true,
        }));
        let mut retained: HashMap<&str, usize> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.path.as_str(), i))
            .collect();
        let mut partial = HashSet::new();
        for f in &map.folders {
            if (f.grouped_files > 0 || f.grouped_bytes > 0)
                && let Some(&i) = retained.get(f.path.as_str())
            {
                partial.insert(i);
            }
            if !retained.contains_key(f.path.as_str())
                && let Some(&i) = retained.get(parent(&f.path))
            {
                partial.insert(i);
            }
        }
        retained.clear();
        for index in partial {
            nodes[index].complete = false;
        }
        Self {
            at: 0,
            root: map.root.clone(),
            nodes,
        }
    }
    fn bytes(&self) -> usize {
        self.nodes.iter().map(|n| n.path.len()).sum::<usize>() + self.root.len()
    }
}
pub(super) fn valid(frames: &[Frame]) -> bool {
    frames.len() <= MAX_FRAMES
        && frames.iter().map(Frame::bytes).sum::<usize>() <= MAX_TEXT
        && frames.iter().map(|f| f.nodes.len()).sum::<usize>() <= MAX_NODES
        && frames.iter().all(|f| {
            bounded(&f.root, "")
                && f.nodes.len() <= FRAME_NODES
                && f.nodes.iter().all(|n| {
                    bounded(&n.path, "") && volume(&n.path).eq_ignore_ascii_case(volume(&f.root))
                })
        })
}
pub(super) fn prune(frames: &mut Vec<Frame>, since: u64, at: u64) {
    frames.retain(|f| (since..=at).contains(&f.at));
    frames.sort_by_key(|f| f.at);
    let (mut nodes, mut text, mut count) = (0, 0, 0);
    for f in frames.iter().rev().take(MAX_FRAMES) {
        nodes += f.nodes.len();
        text += f.bytes();
        if nodes > MAX_NODES || text > MAX_TEXT {
            break;
        }
        count += 1;
    }
    keep_latest(frames, count);
}

#[derive(Default)]
pub(crate) struct Tree {
    by_parent: BTreeMap<String, Vec<Delta>>,
}
impl Tree {
    pub(crate) fn expandable(&self, path: &str) -> bool {
        self.by_parent.contains_key(&key(path))
    }
    pub(crate) fn children(&self, path: &str) -> Vec<Delta> {
        self.by_parent.get(&key(path)).cloned().unwrap_or_default()
    }
}

impl History {
    // Compare two recorded, complete maps of the same volume. The frames
    // never contribute to the drive totals or to the top-level ranking.
    pub(crate) fn folder_tree(&self, start: u64, end: u64) -> Tree {
        let mut tree = Tree::default();
        let mut frames = self.data.frames.iter().filter(|f| {
            (start..=end).contains(&f.at)
                && volume(&f.root).eq_ignore_ascii_case(&self.selected)
                && f.root
                    .trim_end_matches(['\\', '/'])
                    .eq_ignore_ascii_case(&self.selected)
        });
        let Some(first) = frames.next() else {
            return tree;
        };
        let Some(last) = frames.next_back() else {
            return tree;
        };
        if first.at >= last.at {
            return tree;
        }
        let mut pairs: BTreeMap<String, [Option<&Branch>; 2]> = BTreeMap::new();
        for (side, frame) in [first, last].into_iter().enumerate() {
            for node in &frame.nodes {
                pairs.entry(key(&node.path)).or_default()[side] = Some(node);
            }
        }
        let mut absent = [HashSet::new(), HashSet::new()];
        for (name, pair) in &pairs {
            let base = parent(name);
            let Some(parents) = pairs.get(base) else {
                continue;
            };
            let mut missing = false;
            for i in 0..2 {
                if pair[i].is_none() {
                    if parents[i].is_some_and(|n| n.complete) || absent[i].contains(base) {
                        absent[i].insert(name.clone());
                    } else {
                        missing = true;
                    }
                }
            }
            if missing {
                continue;
            }
            let delta = i128::from(pair[1].map_or(0, |n| n.bytes))
                - i128::from(pair[0].map_or(0, |n| n.bytes));
            if delta == 0 {
                continue;
            }
            let node = pair[1].or(pair[0]).unwrap();
            let label = node.path.rsplit(['\\', '/']).next().unwrap_or(&node.path);
            tree.by_parent
                .entry(base.to_owned())
                .or_default()
                .push(Delta {
                    label: label.to_owned(),
                    literal: true,
                    path: node.path.clone(),
                    delta,
                    recurring: false,
                    sudden: false,
                    scope: "Map".into(),
                });
        }
        for rows in tree.by_parent.values_mut() {
            rows.sort_by_key(|r| std::cmp::Reverse(r.delta.abs()));
        }
        tree
    }

    pub(crate) fn branch_trail(&self, path: &str, start: u64, end: u64) -> Vec<(u64, u64)> {
        let target = key(path);
        let mut trail: Vec<_> = self
            .data
            .frames
            .iter()
            .rev()
            .filter(|f| (start..=end).contains(&f.at))
            .filter_map(|f| {
                f.nodes
                    .iter()
                    .find(|n| key(&n.path) == target)
                    .map(|n| (f.at, n.bytes))
            })
            .take(20)
            .collect();
        trail.reverse();
        trail
    }
}
