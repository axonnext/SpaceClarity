//! AI models on this PC, where the programs that use them keep them. Nothing
//! is loaded, and no provider of models is contacted.
use super::{
    projects::{directory, inside},
    *,
};

mod ollama;

const WEIGHTS_NOTICE: &str =
    "Model weights only. Back up custom models before permanently deleting them.";
const DOWNLOAD_NOTICE: &str = "Downloaded model. An app downloads it again when it needs it.";
const SHARED_NOTICE: &str = "Shared model store. Manage these files in the original application.";
const WHOLE_NOTICE: &str =
    "Everything that only this model uses. Back up models that you made yourself first.";
const CACHE_NOTICE: &str =
    "Rebuildable cached files. Close the application to release files in use.";

const HUGGING_FACE: &str = "Hugging Face";
const MODELSCOPE: &str = "ModelScope";
const LM_STUDIO: &str = "LM Studio";
const WHISPER: &str = "Whisper";
const GPT4ALL: &str = "GPT4All";
const COMFYUI: &str = "ComfyUI";
const OLLAMA: &str = "Ollama";
const JAN: &str = "Jan";
const PYTORCH: &str = "PyTorch";
const KERAS: &str = "Keras";
const CLIP: &str = "OpenAI CLIP";
const TENSORFLOW: &str = "TensorFlow Hub";
const COQUI: &str = "Coqui TTS";
/// What Hugging Face keeps to make its downloads quicker.
const XET: &str = "xet";
/// The folder that TensorFlow Hub makes among the temporary files.
const TENSORFLOW_FOLDER: &str = "tfhub_modules";

/// ComfyUI also keeps small files for its models. Those aren't worth a row.
const SMALLEST: u64 = 10 * MIB;
/// Folders inside ComfyUI's models folder.
const MAX_DEPTH: usize = 4;
const MAX_FILES: usize = 2_000;

fn weights(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        known(
            extension,
            &[
                "safetensors",
                "sft",
                "ckpt",
                "pt",
                "pt2",
                "pth",
                "bin",
                "gguf",
                "onnx",
            ],
        )
    })
}

fn file_name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

fn extension(path: &Path) -> Option<&str> {
    path.extension().and_then(|ending| ending.to_str())
}

/// The model that a folder with one of these starts is for.
fn after(folder: &Path, starts: &[&str]) -> Option<String> {
    let name = file_name(folder)?;
    let model = starts.iter().find_map(|start| name.strip_prefix(start))?;
    (!model.is_empty()).then(|| model.replace("--", "/"))
}

/// The folders of TensorFlow Hub have checksums for names. The name of the
/// model is in a small file beside each one.
fn tensorflow_name(folder: &Path) -> Option<String> {
    let sum = file_name(folder)?;
    if sum.len() != 40 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let beside = folder.with_file_name(format!("{sum}.descriptor.txt"));
    let small = fs::symlink_metadata(&beside).is_ok_and(|m| m.is_file() && m.len() < 4096);
    let text = small.then(|| fs::read_to_string(beside).ok()).flatten();
    let module = text.as_deref().and_then(|text| {
        let module = text.lines().next()?.strip_prefix("Module: ")?.trim();
        let module = module.strip_prefix("https://").unwrap_or(module);
        let module = module.strip_prefix("tfhub.dev/").unwrap_or(module);
        (!module.is_empty()).then(|| module.to_owned())
    });
    Some(module.unwrap_or_else(|| sum.to_owned()))
}

/// Whether the entry for temporary files leaves this folder to the models.
pub(super) fn kept_among_temporary_files(rule: &Rule, folder: &Path) -> bool {
    rule.group == TEMPORARY
        && folder.parent() == Some(rule.path.as_path())
        && file_name(folder).is_some_and(|name| known(name, &[TENSORFLOW_FOLDER]))
}

/// What a variable of this name says.
pub(super) type Variables<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

/// Programs with one file for each model, all in the same folder: that folder
/// in the profile, and the endings of those files.
const SINGLE_FILES: [(&str, &str, &[&str]); 3] = [
    (WHISPER, ".cache/whisper", &["pt"]),
    (CLIP, ".cache/clip", &["pt"]),
    (KERAS, ".keras/models", &["h5", "hdf5", "keras"]),
];

impl Catalogue<'_> {
    /// `places` may have a copy of ComfyUI in them, like the top of a drive.
    /// Models take up a lot of space, so the programs for them have variables
    /// for people who keep them on another drive.
    pub(super) fn ai_models(&mut self, places: &[PathBuf], variables: Variables<'_>) {
        let loc = self.loc;
        // The folders that these variables name, and then the usual one.
        let stores = |moved: &[(&str, &str)], usual: Option<PathBuf>| {
            let moved = moved.iter().filter_map(|(name, below)| {
                let path = variables(name)?;
                local_volume(&path).then(|| {
                    let path = crate::Core::platform::long_path(&path);
                    path.join(below).components().collect()
                })
            });
            let mut stores: Vec<PathBuf> = Vec::new();
            for path in moved.chain(usual) {
                if !stores.iter().any(|other| same_path(other, &path)) {
                    stores.push(path);
                }
            }
            stores
        };
        let home = |below: &str| loc.profile.as_ref().map(|home| home.join(below));
        let gpt4all = loc.local.join("nomic.ai/GPT4All");
        for file in self.files_in(&gpt4all, 0) {
            let name = file_name(&file).unwrap_or_default().to_ascii_lowercase();
            if name.ends_with(".gguf") || (name.starts_with("ggml-") && name.ends_with(".bin")) {
                self.model_file(GPT4ALL, &file, WEIGHTS_NOTICE, false);
            }
        }
        for store in stores(&[("OLLAMA_MODELS", "")], home(".ollama/models")) {
            self.ollama_models(&store);
        }
        // Each model has a folder of its own. Its versions share files, so
        // they go together.
        for store in stores(
            &[
                ("HF_HUB_CACHE", ""),
                ("HUGGINGFACE_HUB_CACHE", ""),
                ("HF_HOME", "hub"),
            ],
            home(".cache/huggingface/hub"),
        ) {
            for repo in self.access.directories(&store, self.stop) {
                if let Some(model) = after(&repo, &["models--"]) {
                    let label = format!("{HUGGING_FACE} — {model}");
                    self.model_folder(&label, repo.clone(), Action::Tree, DOWNLOAD_NOTICE);
                }
            }
        }
        for store in stores(
            &[("HF_XET_CACHE", ""), ("HF_HOME", XET)],
            home(".cache/huggingface/xet"),
        ) {
            let label = format!("{HUGGING_FACE} — {XET}");
            self.model_folder(&label, store, Action::Tree, CACHE_NOTICE);
        }
        // These have a folder for each publisher, with one for each model.
        for (app, relative, notice) in [
            (LM_STUDIO, ".lmstudio/models", WEIGHTS_NOTICE),
            (LM_STUDIO, ".cache/lm-studio/models", WEIGHTS_NOTICE),
            (MODELSCOPE, ".cache/modelscope/hub/models", DOWNLOAD_NOTICE),
        ] {
            for store in stores(&[], home(relative)) {
                self.models_of_publishers(app, &store, notice);
            }
        }
        // Newer versions of ModelScope have one folder for both names.
        for store in stores(
            &[("MODELSCOPE_CACHE", "models")],
            home(".cache/modelscope/models"),
        ) {
            self.models_of_publishers(MODELSCOPE, &store, DOWNLOAD_NOTICE);
        }
        for (app, relative, endings) in SINGLE_FILES {
            let moved: &[_] = match app {
                KERAS => &[("KERAS_HOME", "models")],
                _ => &[],
            };
            for store in stores(moved, home(relative)) {
                for file in self.files_in(&store, 0) {
                    if extension(&file).is_some_and(|ending| known(ending, endings)) {
                        self.model_file(app, &file, DOWNLOAD_NOTICE, false);
                    }
                }
            }
        }
        for store in stores(&[("TORCH_HOME", "hub")], home(".cache/torch/hub")) {
            for file in self.files_in(&store.join("checkpoints"), 0) {
                let trained =
                    |name| weights(name) || name.ends_with(".th") || name.ends_with(".tar");
                if file_name(&file).is_some_and(trained) {
                    self.model_file(PYTORCH, &file, DOWNLOAD_NOTICE, false);
                }
            }
            // The code of a model, if it was loaded with that.
            for repo in self.access.directories(&store, self.stop) {
                if repo.join("hubconf.py").is_file()
                    && let Some(name) = file_name(&repo)
                {
                    let label = format!("{PYTORCH} — {name}");
                    self.model_folder(&label, repo.clone(), Action::Tree, DOWNLOAD_NOTICE);
                }
            }
        }
        // The usual place for these is among the temporary files, which leave
        // this folder alone.
        let temporary: Vec<_> = self
            .rules
            .iter()
            .filter(|rule| rule.group == TEMPORARY)
            .map(|rule| rule.path.join(TENSORFLOW_FOLDER))
            .collect();
        for store in stores(&[("TFHUB_CACHE_DIR", "")], None)
            .into_iter()
            .chain(temporary)
        {
            for folder in self.access.directories(&store, self.stop) {
                if let Some(name) = tensorflow_name(&folder) {
                    let label = format!("{TENSORFLOW} — {name}");
                    self.model_folder(&label, folder.clone(), Action::Tree, DOWNLOAD_NOTICE);
                }
            }
        }
        for store in stores(
            &[("TTS_HOME", "tts"), ("XDG_DATA_HOME", "tts")],
            Some(loc.local.join("tts")),
        ) {
            for folder in self.access.directories(&store, self.stop) {
                let kinds = [
                    "tts_models--",
                    "vocoder_models--",
                    "voice_conversion_models--",
                ];
                if let Some(model) = after(&folder, &kinds) {
                    let label = format!("{COQUI} — {model}");
                    self.model_folder(&label, folder.clone(), Action::Tree, DOWNLOAD_NOTICE);
                }
            }
        }
        for relative in ["llamacpp/models", "mlx/models", "models"] {
            let store = loc.roaming.join("Jan/data").join(relative);
            self.jan_models(&store, &store, 0);
        }
        for models in self.comfyui_folders(places) {
            for file in self.files_in(&models, SMALLEST) {
                if file_name(&file).is_some_and(weights) {
                    self.model_file(COMFYUI, &file, WEIGHTS_NOTICE, true);
                }
            }
        }
    }

    /// Only the size is shown if nothing says which model needs what.
    fn ollama_models(&mut self, store: &Path) {
        if !directory(store) {
            return;
        }
        let models = self
            .access
            .observe(store, |_| ollama::read(store, self.stop))
            .unwrap_or_default();
        if models.is_empty() && !cancelled(self.stop) {
            self.model_folder(
                OLLAMA,
                store.join("blobs"),
                Action::InspectOnly,
                SHARED_NOTICE,
            );
        }
        if !trusted(store) || !self.outside_programs(store) || self.personal(store) {
            return;
        }
        let store = crate::Core::platform::native(store);
        for models in models {
            let names = models.names.join(", ");
            self.rules.push(Rule {
                id: format!(
                    "{MODELS}/{}/{}",
                    store.to_string_lossy().to_lowercase(),
                    names.to_lowercase()
                ),
                group: MODELS.into(),
                label: format!("{OLLAMA} — {names}"),
                detail: WHOLE_NOTICE.into(),
                running: false,
                path: store.clone(),
                action: Action::Tree,
                default_selected: false,
                min_age_days: 0,
                min_bytes: 0,
                reach: Reach {
                    files: models
                        .files
                        .iter()
                        .map(|file| crate::Core::platform::native(file))
                        .collect(),
                    ..Default::default()
                },
            });
        }
    }

    /// A folder for each publisher, with one for each model, or one for both.
    fn models_of_publishers(&mut self, app: &str, store: &Path, notice: &str) {
        for publisher in self.access.directories(store, self.stop) {
            if app == MODELSCOPE
                && directory(&publisher.join("snapshots"))
                && let Some(name) = file_name(&publisher).filter(|name| name.contains("--"))
            {
                let label = format!("{app} — {}", name.replace("--", "/"));
                self.model_folder(&label, publisher.clone(), Action::Tree, notice);
                continue;
            }
            for model in self.access.directories(&publisher, self.stop) {
                if let Some(name) = file_name(&model)
                    && !name.starts_with('.')
                {
                    let label = format!("{app} — {name}");
                    self.model_folder(&label, model.clone(), Action::Tree, notice);
                }
            }
        }
    }

    /// Jan's folders have the names of publishers and models, so its models
    /// are where the files are.
    fn jan_models(&mut self, store: &Path, folder: &Path, depth: usize) {
        let model = depth > 0
            && self
                .files_in(folder, 0)
                .iter()
                .any(|file| extension(file).is_some_and(|ending| known(ending, &["gguf"])));
        if model {
            let name = folder.strip_prefix(store).unwrap_or(folder);
            let name = name.to_string_lossy().replace('\\', "/");
            let label = format!("{JAN} — {name}");
            self.model_folder(&label, folder.to_owned(), Action::Tree, WHOLE_NOTICE);
        } else if depth < MAX_DEPTH {
            for inside in self.access.directories(folder, self.stop) {
                self.jan_models(store, &inside, depth + 1);
            }
        }
    }

    /// The models folders of ComfyUI. Its own app uses Documents. Others are
    /// wherever they were unpacked.
    fn comfyui_folders(&self, places: &[PathBuf]) -> Vec<PathBuf> {
        let loc = self.loc;
        let mut found: Vec<PathBuf> = Vec::new();
        let shared = loc.local.join("Comfy-Desktop/ComfyUI-Shared/models");
        if directory(&shared) {
            found.push(shared);
        }
        let parents = loc
            .profile
            .iter()
            .chain(&loc.own)
            .chain(places)
            .cloned()
            .chain(loc.profile.iter().flat_map(|home| {
                ["Projects", "source", "source/repos", "repos", "Dev"].map(|name| home.join(name))
            }))
            .chain(loc.documents.iter().map(|docs| docs.join("GitHub")));
        for parent in parents {
            for folder in self.access.directories(&parent, self.stop) {
                let named = |name: &str| name.to_ascii_lowercase().starts_with("comfyui");
                if !file_name(&folder).is_some_and(named) {
                    continue;
                }
                // The portable version has it one folder further down.
                for install in [folder.join("ComfyUI"), folder] {
                    let models = install.join("models");
                    if directory(&models)
                        && directory(&install.join("custom_nodes"))
                        && !found.iter().any(|other| same_path(other, &models))
                    {
                        found.push(models);
                    }
                }
            }
        }
        found
    }

    /// The files of at least this size in a folder and, for a folder of
    /// models that has more folders in it, in those.
    fn files_in(&self, folder: &Path, smallest: u64) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut folders = vec![(folder.to_owned(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            if cancelled(self.stop) || files.len() >= MAX_FILES {
                break;
            }
            let inside = self.access.observe(&folder, |entries| {
                let mut inside = (Vec::new(), Vec::new());
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Ok(meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if is_link(&meta) || is_system(&meta) {
                        continue;
                    }
                    if meta.is_file() && meta.len() >= smallest {
                        inside.0.push(path);
                    } else if meta.is_dir() && smallest > 0 && depth < MAX_DEPTH {
                        inside.1.push((path, depth + 1));
                    }
                }
                Ok(inside)
            });
            if let Ok((mut found, below)) = inside {
                found.sort();
                files.append(&mut found);
                folders.extend(below);
            }
        }
        files.truncate(MAX_FILES);
        files
    }

    fn outside_programs(&self, path: &Path) -> bool {
        !self
            .loc
            .programs
            .iter()
            .chain([&self.loc.windows, &self.loc.common])
            .any(|base| overlap(base, path))
    }

    fn personal(&self, path: &Path) -> bool {
        let folders = self.loc.personal.iter().chain(&self.loc.downloads);
        folders.into_iter().any(|p| overlap(p, path))
    }

    /// One model that has a folder to itself.
    fn model_folder(&mut self, label: &str, path: PathBuf, action: Action, notice: &str) {
        if !cancelled(self.stop)
            && directory(&path)
            && self.outside_programs(&path)
            && !self.rules.iter().any(|r| {
                r.action.directory()
                    && overlap(&r.path, &path)
                    && !path
                        .parent()
                        .is_some_and(|store| kept_among_temporary_files(r, store))
            })
        {
            self.add(MODELS, label, notice, path, action, false, 0, 0);
        }
    }

    /// One model that is a single file beside others. `own` allows for one
    /// in a personal folder.
    fn model_file(&mut self, app: &str, file: &Path, notice: &str, own: bool) {
        let file = crate::Core::platform::native(file);
        let (Some(folder), Some(name)) = (file.parent(), file_name(&file)) else {
            return;
        };
        if cancelled(self.stop)
            || name.starts_with('.')
            || !trusted(folder)
            || !self.outside_programs(folder)
            || (!own && self.personal(folder))
            || !self.seen.insert(folded(&file))
        {
            return;
        }
        self.rules.push(Rule {
            id: format!("{MODELS}/{}", file.to_string_lossy().to_lowercase()),
            group: MODELS.into(),
            label: format!("{app} — {name}"),
            detail: notice.into(),
            running: false,
            path: folder.to_owned(),
            action: Action::Tree,
            default_selected: false,
            min_age_days: 0,
            min_bytes: 0,
            reach: Default::default(),
        });
    }
}

/// The files that go with a model. What is left are cards and settings beside
/// it, and the other models in the same folder.
pub(super) fn accepts_model_file(rule: &Rule, file: &Path) -> bool {
    if rule.group != MODELS || rule.default_selected || rule.action != Action::Tree {
        return false;
    }
    let Some((folders, name)) = inside(rule, file) else {
        return false;
    };
    let single = |model| folders.is_empty() && name == model;
    match rule.label.split_once(" — ") {
        // Uploads that were interrupted are in it as well.
        Some((HUGGING_FACE, XET)) => {
            let caches = ["chunk_cache", "chunk-cache", "shard_cache", "shard-cache"];
            folders.iter().any(|folder| known(folder, &caches))
                || folders
                    .first()
                    .is_some_and(|folder| known(folder, &["logs"]))
        }
        // Its folder is a cache for this one model.
        Some((HUGGING_FACE | MODELSCOPE | TENSORFLOW, _)) => true,
        // People can keep recordings of voices with a model.
        Some((COQUI, _)) => !folders.iter().any(|folder| known(folder, &["voices"])),
        Some((LM_STUDIO, _)) => folders.is_empty() && !name.starts_with('.') && weights(name),
        Some((JAN, _)) => folders.is_empty() && !name.starts_with('.'),
        Some((OLLAMA, _)) => rule.reach.files.iter().any(|other| other == file),
        // The code of a model has a folder. Its weights are among others.
        Some((PYTORCH, model)) => single(model) || file_name(&rule.path) == Some(model),
        Some((WHISPER | GPT4ALL | COMFYUI | CLIP | KERAS, model)) => single(model),
        _ => false,
    }
}

/// The weights go first. If a program is using them, the rest of the model
/// has to stay as well.
pub(super) fn weights_go_first(rule: &Rule, file: &Path) -> bool {
    match rule.label.split_once(" — ") {
        Some((OLLAMA, _)) => rule.reach.files.first().is_some_and(|first| first == file),
        Some((JAN, _)) => extension(file).is_some_and(|ending| known(ending, &["gguf"])),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::catalog::catalogue_fixtures::{catalogue, fixture};

    fn put(path: &Path, bytes: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path).unwrap().set_len(bytes).unwrap();
    }

    #[test]
    fn every_model_has_its_own_row_and_ollama_is_only_shown() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let hub = ".cache/huggingface/hub";
        for file in [
            ".lmstudio/models/publisher/Model-A/a.gguf",
            ".cache/lm-studio/models/publisher/Model-LoRA/lora-merged.gguf",
            ".ollama/models/blobs/sha256-12",
            ".cache/huggingface/hub/models--openai--whisper-small/blobs/ab12",
            ".cache/huggingface/hub/models--gpt2/refs/main",
            ".cache/huggingface/hub/datasets--publisher--data/blobs/ab12",
            ".cache/huggingface/hub/version.txt",
            ".cache/modelscope/hub/models/Qwen/Qwen2/model.safetensors",
            ".cache/whisper/large-v3.pt",
            ".cache/whisper/notes.txt",
        ] {
            put(&home.join(file), 5);
        }
        for file in ["phi.Q4_0.gguf", "ggml-old.bin", "localdocs_v3.db"] {
            put(&loc.local.join("nomic.ai/GPT4All").join(file), 5);
        }
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.ai_models(&[], &|_| None);
            let count = c.rules.len();
            c.ai_models(&[], &|_| None);
            assert_eq!(c.rules.len(), count);
            let mut labels: Vec<_> = c.rules.iter().map(|r| r.label.as_str()).collect();
            labels.sort_unstable();
            assert_eq!(
                labels,
                [
                    "GPT4All — ggml-old.bin",
                    "GPT4All — phi.Q4_0.gguf",
                    "Hugging Face — gpt2",
                    "Hugging Face — openai/whisper-small",
                    "LM Studio — Model-A",
                    "LM Studio — Model-LoRA",
                    "ModelScope — Qwen2",
                    "Ollama",
                    "Whisper — large-v3.pt",
                ]
            );
            let mut ids: Vec<_> = c.rules.iter().map(|r| &r.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), count);
            for rule in &c.rules {
                assert_eq!(rule.group, MODELS);
                assert!(rule.requires_review() && !rule.auto_selectable() && !rule.weekly());
                assert!(!rule.default_selected && rule.literal_label());
                assert_eq!(rule.action.inspect_only(), rule.label == "Ollama");
                assert!(!accepts_model_file(rule, &rule.path.join("../other.gguf")));
            }
            let rule = |label: &str| c.rules.iter().find(|r| r.label == label).unwrap();
            let accepts = |label: &str, file: &str| {
                let rule = rule(label);
                accepts_model_file(rule, &rule.path.join(file))
            };
            // A model from Hugging Face is a cache as a whole.
            let whisper = "Hugging Face — openai/whisper-small";
            assert_eq!(
                rule(whisper).path,
                home.join(hub).join("models--openai--whisper-small")
            );
            for file in ["blobs/ab12", "refs/main", "snapshots/12/config.json"] {
                assert!(accepts(whisper, file), "{file}");
            }
            assert!(accepts("ModelScope — Qwen2", "configuration.json"));
            assert!(accepts("LM Studio — Model-LoRA", "lora-merged.gguf"));
            for file in [
                "config.json",
                "README.md",
                "backup/test.gguf",
                ".hidden.gguf",
            ] {
                assert!(!accepts("LM Studio — Model-A", file), "{file}");
            }
            // The others are single files in a folder that has more in it.
            assert!(accepts("GPT4All — phi.Q4_0.gguf", "phi.Q4_0.gguf"));
            for file in ["ggml-old.bin", "localdocs_v3.db", "sub/phi.Q4_0.gguf"] {
                assert!(!accepts("GPT4All — phi.Q4_0.gguf", file), "{file}");
            }
            assert!(!accepts("Ollama", "sha256-12"));
        }
    }

    #[test]
    fn comfyui_is_found_where_people_unpack_it() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let drive = home.join("Drive");
        let portable = drive.join("ComfyUI_windows_portable/ComfyUI");
        let desktop = home.join("Documents/ComfyUI");
        let other = home.join("Projects/ComfyUI-notes");
        for install in [&portable, &desktop] {
            put(
                &install.join("custom_nodes/node/model.safetensors"),
                20 * MIB,
            );
            put(&install.join("models/checkpoints/xl.safetensors"), 20 * MIB);
            put(&install.join("models/vae/sub/vae.pt"), 11 * MIB);
            put(&install.join("models/vae/small.pt"), MIB);
            put(&install.join("models/checkpoints/notes.txt"), 20 * MIB);
            put(&install.join("output/image.bin"), 20 * MIB);
        }
        put(&other.join("models/a.safetensors"), 20 * MIB);
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|_| None);
        assert_eq!(c.rules.len(), 2);
        assert!(c.rules.iter().all(|r| r.path.starts_with(&desktop)));
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[drive.clone(), drive], &|_| None);
        assert_eq!(c.rules.len(), 4);
        let rule = c
            .rules
            .iter()
            .find(|r| r.path == portable.join("models/checkpoints"))
            .unwrap();
        assert_eq!(rule.label, "ComfyUI — xl.safetensors");
        assert!(accepts_model_file(rule, &rule.path.join("xl.safetensors")));
        assert!(!accepts_model_file(
            rule,
            &rule.path.join("other.safetensors")
        ));
    }

    fn found(c: &Catalogue<'_>, app: &str) -> Vec<String> {
        let mut names: Vec<_> = c
            .rules
            .iter()
            .filter(|rule| rule.group == MODELS)
            .filter_map(|rule| {
                assert!(rule.requires_review() && !rule.auto_selectable() && !rule.weekly());
                assert!(!rule.default_selected && rule.literal_label());
                let (other, model) = rule.label.split_once(" — ")?;
                (other == app).then(|| model.to_owned())
            })
            .collect();
        names.sort();
        names
    }

    fn accepted<'a>(c: &Catalogue<'_>, label: &str, files: &[&'a str]) -> Vec<&'a str> {
        let rule = c.rules.iter().find(|rule| rule.label == label).unwrap();
        let mut files = files.to_vec();
        files.retain(|file| accepts_model_file(rule, &rule.path.join(file)));
        files
    }

    #[test]
    fn models_of_python_libraries_have_rows_and_other_files_stay() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        for file in [
            ".cache/torch/hub/checkpoints/resnet50-0676ba61.pth",
            ".cache/torch/hub/checkpoints/demucs.th",
            ".cache/torch/hub/checkpoints/notes.txt",
            ".cache/torch/hub/team_vision_main/hubconf.py",
            ".cache/torch/hub/team_vision_main/models/net.py",
            ".cache/torch/hub/mine/net.py",
            ".cache/torch/hub/trusted_list",
            ".cache/clip/ViT-B-32.pt",
            ".cache/clip/labels.txt",
            ".keras/models/vgg16.h5",
            ".keras/models/net.keras",
            ".keras/keras.json",
            ".keras/datasets/mnist.npz",
            ".cache/huggingface/xet/server/chunk_cache/a/b",
            ".cache/huggingface/xet/server/staging/a",
            ".cache/modelscope/models/Qwen--Qwen3/snapshots/master/model.safetensors",
        ] {
            put(&home.join(file), 5);
        }
        for file in [
            "tts/tts_models--en--ljspeech--vits/model_file.pth",
            "tts/vocoder_models--en--ljspeech--hifigan/model_file.pth",
            "tts/tts_models/notes.txt",
        ] {
            put(&loc.local.join(file), 5);
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|_| None);
        let all = ["demucs.th", "resnet50-0676ba61.pth", "team_vision_main"];
        assert_eq!(found(&c, PYTORCH), all);
        assert_eq!(found(&c, CLIP), ["ViT-B-32.pt"]);
        assert_eq!(found(&c, KERAS), ["net.keras", "vgg16.h5"]);
        assert_eq!(found(&c, HUGGING_FACE), [XET]);
        assert_eq!(found(&c, MODELSCOPE), ["Qwen/Qwen3"]);
        let all = ["en/ljspeech/hifigan", "en/ljspeech/vits"];
        assert_eq!(found(&c, COQUI), all);
        for (label, files, taken) in [
            (
                "PyTorch — demucs.th",
                &["demucs.th", "resnet50-0676ba61.pth", "a/demucs.th"][..],
                &["demucs.th"][..],
            ),
            (
                "PyTorch — team_vision_main",
                &["hubconf.py", "models/net.py"],
                &["hubconf.py", "models/net.py"],
            ),
            (
                "Keras — vgg16.h5",
                &["vgg16.h5", "net.keras"],
                &["vgg16.h5"],
            ),
            (
                "Hugging Face — xet",
                &[
                    "server/chunk_cache/a/b",
                    "server/shard-cache/c",
                    "logs/a.log",
                    "server/staging/a",
                    "server/logs.txt",
                ],
                &[
                    "server/chunk_cache/a/b",
                    "server/shard-cache/c",
                    "logs/a.log",
                ],
            ),
            (
                "Coqui TTS — en/ljspeech/vits",
                &["model_file.pth", "config.json", "voices/me.wav"],
                &["model_file.pth", "config.json"],
            ),
        ] {
            assert_eq!(accepted(&c, label, files), taken, "{label}");
        }
    }

    #[test]
    fn variables_name_other_drives_and_the_usual_folder_still_counts() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let drive = home.join("Drive");
        for file in [
            "hf/hub/models--team--a/blobs/a",
            "hf/xet/server/shard_cache/a",
            "torch/hub/checkpoints/a.pth",
            "keras/models/a.keras",
            "scope/models/team/a/model.bin",
            "voices/tts/tts_models--en--a/model_file.pth",
        ] {
            put(&drive.join(file), 5);
        }
        put(
            &home.join(".cache/huggingface/hub/models--team--b/blobs/a"),
            5,
        );
        let variables = |name: &str| {
            Some(match name {
                "HF_HOME" => drive.join("hf"),
                "HF_HUB_CACHE" => home.join(".cache/huggingface/hub"),
                "TORCH_HOME" => drive.join("torch"),
                "KERAS_HOME" => drive.join("keras"),
                "MODELSCOPE_CACHE" => drive.join("scope"),
                "TTS_HOME" => drive.join("voices"),
                // Not a place on this PC.
                "OLLAMA_MODELS" => "models".into(),
                _ => return None,
            })
        };
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &variables);
        assert_eq!(found(&c, HUGGING_FACE), ["team/a", "team/b", XET]);
        for (app, model) in [
            (PYTORCH, "a.pth"),
            (KERAS, "a.keras"),
            (MODELSCOPE, "a"),
            (COQUI, "en/a"),
        ] {
            assert_eq!(found(&c, app), [model]);
        }
        assert_eq!(c.rules.len(), 7);
        // A variable can't make a personal folder one for models.
        let (_guard, loc) = fixture();
        let own = loc.personal[0].join("hf");
        put(&own.join("hub/models--team--a/blobs/a"), 5);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|name| (name == "HF_HOME").then(|| own.clone()));
        assert!(c.rules.is_empty());
    }

    #[test]
    fn tensorflow_models_are_not_temporary_files() {
        let (_guard, loc) = fixture();
        let temp = loc.local.join("Temp");
        let store = temp.join("tfhub_modules");
        let (one, two) = ("0a".repeat(20), "0b".repeat(20));
        for file in [&one, &two] {
            put(&store.join(file).join("saved_model.pb"), 5);
        }
        put(&store.join("other/saved_model.pb"), 5);
        fs::write(
            store.join(format!("{one}.descriptor.txt")),
            "Module: https://tfhub.dev/google/sentences/4\nDownload Time: x",
        )
        .unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.configured_temp(temp.clone(), &[]);
        c.ai_models(&[], &|_| None);
        assert_eq!(found(&c, TENSORFLOW), [&two, "google/sentences/4"]);
        let rule = &c.rules[0];
        assert_eq!((rule.group.as_str(), &rule.path), (TEMPORARY, &temp));
        assert!(!enters_folder(rule, &store));
        assert!(enters_folder(rule, &temp.join("other")));
        assert!(enters_folder(rule, &temp.join("other/tfhub_modules")));
        assert!(enters_folder(
            &c.rules[1],
            &store.join(&one).join("variables")
        ));
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|name| {
            (name == "TFHUB_CACHE_DIR").then(|| store.clone())
        });
        assert_eq!(c.rules.len(), 2);
    }

    #[test]
    fn a_model_in_use_by_its_program_stays_complete() {
        let (_guard, loc) = fixture();
        let home = loc.profile.as_ref().unwrap();
        let data = loc.roaming.join("Jan/data");
        for file in [
            "llamacpp/models/janhq/Jan-v3/model.yml",
            "llamacpp/models/janhq/Jan-v3/model.gguf",
            "llamacpp/backends/b1/llama-server.exe",
            "models/huggingface.co/team/phi/phi.gguf",
            "models/huggingface.co/team/empty/notes.txt",
            "threads/a/thread.json",
        ] {
            put(&data.join(file), 5);
        }
        let store = home.join(".ollama/models");
        let weights = ollama::tests::part(&store, 'a', 20 * MIB);
        let licence = ollama::tests::part(&store, 'b', 900);
        let place = "manifests/registry.ollama.ai/library";
        let list = ollama::tests::list(&store, &format!("{place}/phi/4"), "ab");
        ollama::tests::list(&store, &format!("{place}/bert/1"), "b");
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|_| None);
        let models = ["huggingface.co/team/phi", "janhq/Jan-v3"];
        assert_eq!(found(&c, JAN), models);
        assert_eq!(found(&c, OLLAMA), ["bert:1", "phi:4"]);
        let rule = |label: &str| c.rules.iter().find(|rule| rule.label == label).unwrap();
        let jan = rule("Jan — janhq/Jan-v3");
        for (file, taken, first) in [
            ("model.gguf", true, true),
            ("model.yml", true, false),
            ("more/a.gguf", false, true),
        ] {
            assert_eq!(accepts_model_file(jan, &jan.path.join(file)), taken);
            assert_eq!(goes_first(jan, &jan.path.join(file)), first, "{file}");
        }
        let phi = rule("Ollama — phi:4");
        assert_eq!(phi.path, store);
        for (file, taken, first) in [(&weights, true, true), (&list, true, false)] {
            assert_eq!(accepts_model_file(phi, file), taken);
            assert_eq!(goes_first(phi, file), first);
        }
        // The other model needs it too.
        assert!(!accepts_model_file(phi, &licence));
        assert!(!accepts_model_file(rule("Ollama — bert:1"), &licence));
    }

    #[test]
    fn redirected_appdata_does_not_authorise_model_cleanup_of_personal_files() {
        let (_guard, mut loc) = fixture();
        loc.local = loc.personal[0].clone();
        put(&loc.local.join("nomic.ai/GPT4All/model.gguf"), 5);
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.ai_models(&[], &|_| None);
        assert!(c.rules.is_empty());
    }
}
