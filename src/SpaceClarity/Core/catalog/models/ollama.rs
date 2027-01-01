//! Ollama keeps each part of a model once, however many models use it. Its
//! lists say which parts belong to which model. They are searched for the
//! checksums that the parts are named after.
use super::*;
use std::{
    collections::{BTreeMap, HashMap},
    io,
};

const LISTS: [&str; 2] = ["manifests", "manifests-v2"];
/// Lists, licences and settings are much smaller than this.
const MAX_LIST: u64 = MIB;
/// A shared part of at least this size joins two models.
const WEIGHTS: u64 = 10 * MIB;

/// Models that share their weights, which only go together.
#[derive(Debug, PartialEq)]
pub(super) struct Models {
    pub(super) names: Vec<String>,
    /// What nothing else uses. The biggest part is the first.
    pub(super) files: Vec<PathBuf>,
}

struct Part {
    path: PathBuf,
    bytes: u64,
    /// The models that it belongs to.
    used: Vec<usize>,
}

fn unknown() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// The names and types of everything in a folder.
fn entries(folder: &Path) -> io::Result<Vec<(String, PathBuf, fs::Metadata)>> {
    fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|_| unknown())?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            Ok((name, path, meta))
        })
        .collect()
}

/// The checksums in a text, as the names of parts have them.
fn checksums(text: &str) -> impl Iterator<Item = String> {
    text.match_indices("sha256").filter_map(|(at, start)| {
        let rest = text.get(at + start.len()..)?.strip_prefix([':', '-'])?;
        let sum = rest.get(..64)?;
        let more = rest[64..].starts_with(|c: char| c.is_ascii_hexdigit());
        (!more && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.to_ascii_lowercase())
    })
}

/// The name that a person types, from the folders that a list is in.
fn model_name(place: &[String]) -> Option<String> {
    let [host, owner, model, tag] = place else {
        return None;
    };
    let host = host.to_ascii_lowercase().replace("%3a", ":");
    let mut name = String::new();
    if !matches!(host.as_str(), "registry.ollama.ai" | "ollama.com") {
        name = host + "/";
    }
    if !name.is_empty() || !owner.eq_ignore_ascii_case("library") {
        name = name + owner + "/";
    }
    Some(format!("{name}{model}:{tag}"))
}

/// All lists below one of the folders for them. Each is four folders down.
fn lists(
    folder: &Path,
    place: &mut Vec<String>,
    found: &mut BTreeMap<String, Vec<PathBuf>>,
    stop: &AtomicBool,
) -> io::Result<()> {
    for (name, path, meta) in entries(folder)? {
        if cancelled(stop) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // One that is still being written.
        if name.starts_with('.') {
            continue;
        }
        place.push(name);
        if meta.is_dir() && place.len() < 4 {
            lists(&path, place, found, stop)?;
        } else if meta.is_file() && meta.len() <= MAX_LIST {
            let name = model_name(place).ok_or_else(unknown)?;
            found.entry(name).or_default().push(path);
        } else {
            return Err(unknown());
        }
        place.pop();
    }
    Ok(())
}

/// Reads a store of models. An error means that it isn't laid out in a way
/// that is known here, so nothing says what a model consists of.
pub(super) fn read(store: &Path, stop: &AtomicBool) -> io::Result<Vec<Models>> {
    let mut found = BTreeMap::new();
    for (name, path, meta) in entries(store)? {
        if LISTS.contains(&name.as_str()) && meta.is_dir() {
            lists(&path, &mut Vec::new(), &mut found, stop)?;
        } else if name.starts_with("manifest") {
            return Err(unknown());
        }
    }
    let mut parts: HashMap<String, Part> = entries(&store.join("blobs"))?
        .into_iter()
        .filter(|(.., meta)| meta.is_file())
        .filter_map(|(name, path, meta)| {
            let sum = name.strip_prefix("sha256-")?.to_ascii_lowercase();
            (sum.len() == 64).then_some((
                sum,
                Part {
                    path,
                    bytes: meta.len(),
                    used: Vec::new(),
                },
            ))
        })
        .collect();
    let mut sizes: HashMap<u64, Vec<String>> = HashMap::new();
    for (sum, part) in &parts {
        if part.bytes <= MAX_LIST {
            sizes.entry(part.bytes).or_default().push(sum.clone());
        }
    }
    // Which model each one goes with. That's itself at first.
    let mut with: Vec<usize> = (0..found.len()).collect();
    for (model, files) in found.values().enumerate() {
        let mut texts = Vec::new();
        for file in files {
            if cancelled(stop) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let text = fs::read_to_string(file)?;
            // A list can be one of the parts as well.
            for sum in sizes.get(&(text.len() as u64)).into_iter().flatten() {
                let part = parts.get_mut(sum).ok_or_else(unknown)?;
                if !part.used.contains(&model) && fs::read(&part.path)? == text.as_bytes() {
                    part.used.push(model);
                }
            }
            texts.push(text);
        }
        while let Some(text) = texts.pop() {
            for sum in checksums(&text) {
                let Some(part) = parts.get_mut(&sum) else {
                    continue;
                };
                if part.used.contains(&model) {
                    continue;
                }
                part.used.push(model);
                // It can name more of them.
                if part.bytes <= MAX_LIST
                    && let Ok(text) = fs::read_to_string(&part.path)
                    && text.starts_with('{')
                {
                    texts.push(text);
                }
            }
        }
    }
    for part in parts.values().filter(|part| part.bytes >= WEIGHTS) {
        for pair in part.used.windows(2) {
            let (first, second) = (with[pair[0]], with[pair[1]]);
            for model in &mut with {
                if *model == second.max(first) {
                    *model = second.min(first);
                }
            }
        }
    }
    let mut parts: Vec<_> = parts.into_values().collect();
    parts.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    let mut all = Vec::new();
    for group in 0..with.len() {
        let mut models = Models {
            names: Vec::new(),
            files: Vec::new(),
        };
        let own = |part: &&Part| {
            !part.used.is_empty() && part.used.iter().all(|&model| with[model] == group)
        };
        models
            .files
            .extend(parts.iter().filter(own).map(|part| part.path.clone()));
        for (model, (name, files)) in found.iter().enumerate() {
            if with[model] == group {
                models.names.push(name.clone());
                models.files.extend(files.iter().cloned());
            }
        }
        if !models.names.is_empty() {
            all.push(models);
        }
    }
    Ok(all)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::Core::catalog::catalogue_fixtures::fixture;

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn sum(digit: char) -> String {
        String::from_iter([digit; 64])
    }

    pub(in super::super) fn part(store: &Path, digit: char, bytes: u64) -> PathBuf {
        let path = store.join("blobs").join(format!("sha256-{}", sum(digit)));
        put(&path, "");
        fs::File::create(&path).unwrap().set_len(bytes).unwrap();
        path
    }

    /// The list of a model with these parts.
    pub(in super::super) fn list(store: &Path, place: &str, digits: &str) -> PathBuf {
        let path = store.join(place);
        let layers: Vec<_> = digits
            .chars()
            .map(|digit| format!("{{\"digest\":\"sha256:{}\",\"size\":5}}", sum(digit)))
            .collect();
        put(&path, &format!("{{\"layers\":[{}]}}", layers.join(",")));
        path
    }

    fn names(models: &[Models]) -> Vec<String> {
        models.iter().map(|m| m.names.join(", ")).collect()
    }

    #[test]
    fn models_have_what_nothing_else_uses_and_go_together_if_they_share_weights() {
        let (_guard, loc) = fixture();
        let store = loc.local.join("models");
        let stop = AtomicBool::new(false);
        assert!(read(&store, &stop).is_err());
        let weights = part(&store, 'a', 20 * MIB);
        let licence = part(&store, 'b', 900);
        let template = part(&store, 'c', 90);
        let other = part(&store, 'd', 30 * MIB);
        part(&store, 'e', 12 * MIB);
        let base = "manifests/registry.ollama.ai/library";
        let small = list(&store, &format!("{base}/llama3.2/3b"), "abc");
        let alias = list(&store, &format!("{base}/llama3.2/latest"), "abc");
        let own = list(&store, "manifests/registry.ollama.ai/me/mario/1", "a");
        let hub = list(&store, "manifests/hf.co/team/phi/q4", "db");
        put(&store.join(base).join("llama3.2/.new"), "being written");
        let found = read(&store, &stop).unwrap();
        assert_eq!(
            names(&found),
            [
                "hf.co/team/phi:q4",
                "llama3.2:3b, llama3.2:latest, me/mario:1"
            ]
        );
        // Everybody has the licence, so it stays with whoever is left.
        assert_eq!(found[0].files, [other, hub]);
        assert_eq!(found[1].files, [weights, template, small, alias, own]);
        assert!(found.iter().all(|m| !m.files.contains(&licence)));
        // Another layout could say something else about the parts.
        list(&store, "manifests-v3/a/b/c/d", "a");
        assert!(read(&store, &stop).is_err());
    }

    #[test]
    fn a_list_that_names_other_lists_is_followed() {
        let (_guard, loc) = fixture();
        let store = loc.local.join("models");
        let stop = AtomicBool::new(false);
        let weights = part(&store, 'a', 20 * MIB);
        let tensor = part(&store, 'c', 11 * MIB);
        let blob = |digit| list(&store, &format!("blobs/sha256-{}", sum(digit)), "");
        let (one, two, top) = (blob('1'), blob('2'), blob('3'));
        list(
            &store,
            one.strip_prefix(&store).unwrap().to_str().unwrap(),
            "a",
        );
        list(
            &store,
            two.strip_prefix(&store).unwrap().to_str().unwrap(),
            "c",
        );
        list(
            &store,
            top.strip_prefix(&store).unwrap().to_str().unwrap(),
            "12",
        );
        // On Windows it's a copy of the part with the same content.
        let place = "manifests-v2/ollama.com/library/gemma4/latest";
        let named = list(&store, place, "12");
        // The older kind of list for the same model.
        let place = "manifests/registry.ollama.ai/library/gemma4/latest";
        let older = list(&store, place, "a");
        let found = read(&store, &stop).unwrap();
        assert_eq!(names(&found), ["gemma4:latest"]);
        let files: std::collections::HashSet<_> = found[0].files.iter().collect();
        assert_eq!(found[0].files[..2], [weights.clone(), tensor.clone()]);
        assert_eq!(
            files,
            [&weights, &tensor, &one, &two, &top, &named, &older].into()
        );
    }

    #[test]
    fn only_whole_checksums_count_and_unknown_places_are_refused() {
        let text = format!(
            "sha256:{} sha256-{} sha256:{}0 sha256:12 sha256",
            sum('a'),
            sum('B'),
            sum('c')
        );
        assert_eq!(checksums(&text).collect::<Vec<_>>(), [sum('a'), sum('b')]);
        let place =
            |text: &str| model_name(&text.split('/').map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(
            place("localhost%3A5000/library/a/b").unwrap(),
            "localhost:5000/library/a:b"
        );
        assert_eq!(place("ollama.com/me/a/b").unwrap(), "me/a:b");
        assert_eq!(place("ollama.com/library/a"), None);
        let (_guard, loc) = fixture();
        let store = loc.local.join("models");
        part(&store, 'a', 5);
        list(&store, "manifests/ollama.com/library/a", "a");
        assert!(read(&store, &AtomicBool::new(false)).is_err());
    }
}
