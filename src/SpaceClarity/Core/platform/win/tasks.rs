//! Tasks of the Windows task scheduler that run when Windows starts or when
//! somebody signs in.
use super::desktop::with_com;
use std::io;
use windows::{
    Win32::{
        Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            TaskScheduler::{
                IExecAction, IRegisteredTask, ITaskFolder, ITaskService, TASK_ACTION_EXEC,
                TASK_ENUM_HIDDEN, TASK_TRIGGER_BOOT, TASK_TRIGGER_LOGON, TaskScheduler,
            },
            Variant::VARIANT,
        },
    },
    core::{BSTR, Interface, Result},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Task {
    /// Its folders and its name, such as `\Example\Update`.
    pub path: String,
    pub name: String,
    pub author: String,
    pub command: String,
    pub on: bool,
}

/// The tasks of Windows itself are in here.
const WINDOWS: &str = r"\Microsoft\Windows\";

fn failed(error: windows::core::Error) -> io::Error {
    // An error of Windows has its own number in the lower half.
    let code = error.code().0;
    if code as u32 & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error(code & 0xFFFF)
    } else {
        io::Error::other(error)
    }
}

fn connect() -> Result<ITaskService> {
    let nobody = VARIANT::default();
    // SAFETY: COM is ready on this thread, see `with_com`.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&nobody, &nobody, &nobody, &nobody)?;
        Ok(service)
    }
}

/// Whether a task runs when Windows starts or at a sign-in.
fn at_start(task: &IRegisteredTask) -> Result<bool> {
    // SAFETY: only reads the task's own definition.
    unsafe {
        let triggers = task.Definition()?.Triggers()?;
        let mut count = 0;
        triggers.Count(&mut count)?;
        for index in 1..=count {
            let trigger = triggers.get_Item(index)?;
            let (mut kind, mut on) = (Default::default(), VARIANT_BOOL::default());
            trigger.Type(&mut kind)?;
            trigger.Enabled(&mut on)?;
            if on.as_bool() && matches!(kind, TASK_TRIGGER_BOOT | TASK_TRIGGER_LOGON) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn read(task: &IRegisteredTask, path: String) -> Result<Task> {
    // SAFETY: only reads the task's own definition.
    unsafe {
        let definition = task.Definition()?;
        let mut author = BSTR::new();
        let _ = definition
            .RegistrationInfo()
            .and_then(|about| about.Author(&mut author));
        let mut command = String::new();
        let actions = definition.Actions()?;
        let mut count = 0;
        actions.Count(&mut count)?;
        for index in 1..=count {
            let action = actions.get_Item(index)?;
            let mut kind = Default::default();
            action.Type(&mut kind)?;
            if kind == TASK_ACTION_EXEC {
                let action: IExecAction = action.cast()?;
                let (mut file, mut args) = (BSTR::new(), BSTR::new());
                action.Path(&mut file)?;
                let _ = action.Arguments(&mut args);
                let file = file.to_string();
                let file = file.trim().trim_matches('"');
                command = format!("\"{file}\" {args}").trim_end().to_owned();
                break;
            }
        }
        Ok(Task {
            name: task.Name()?.to_string(),
            on: task.Enabled()?.as_bool(),
            author: author.to_string(),
            path,
            command,
        })
    }
}

fn collect(folder: &ITaskFolder, found: &mut Vec<Task>, depth: usize) -> Result<()> {
    // SAFETY: goes through collections by the numbers they give.
    unsafe {
        if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
            for index in 1..=tasks.Count()? {
                let Ok(task) = tasks.get_Item(&VARIANT::from(index)) else {
                    continue;
                };
                let path = task.Path()?.to_string();
                if at_start(&task).unwrap_or(false) {
                    found.extend(read(&task, path));
                }
            }
        }
        if depth == 0 {
            return Ok(());
        }
        let folders = folder.GetFolders(0)?;
        for index in 1..=folders.Count()? {
            let Ok(inside) = folders.get_Item(&VARIANT::from(index)) else {
                continue;
            };
            let path = inside.Path()?.to_string() + r"\";
            if !path
                .get(..WINDOWS.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(WINDOWS))
            {
                collect(&inside, found, depth - 1)?;
            }
        }
    }
    Ok(())
}

/// Every task that runs at the start and doesn't belong to Windows itself.
pub(crate) fn at_startup() -> io::Result<Vec<Task>> {
    with_com(|| {
        let service = connect()?;
        // SAFETY: the service is connected.
        let top = unsafe { service.GetFolder(&BSTR::from(r"\"))? };
        let mut found = Vec::new();
        collect(&top, &mut found, 16)?;
        Ok(found)
    })
    .map_err(failed)
}

fn with_task<T>(path: &str, work: impl FnOnce(&IRegisteredTask) -> Result<T>) -> io::Result<T> {
    with_com(|| {
        let service = connect()?;
        // SAFETY: the service is connected.
        let task = unsafe {
            service
                .GetFolder(&BSTR::from(r"\"))?
                .GetTask(&BSTR::from(path))?
        };
        work(&task)
    })
    .map_err(failed)
}

/// Turn a task on or off, and say what it is afterwards.
pub(crate) fn turn(path: &str, on: bool) -> io::Result<bool> {
    with_task(path, |task| {
        let wanted = if on { VARIANT_TRUE } else { VARIANT_FALSE };
        // SAFETY: changes only whether the task runs.
        unsafe {
            task.SetEnabled(wanted)?;
            Ok(task.Enabled()?.as_bool())
        }
    })
}

/// Whether this account may change a task. Its file has the same permissions.
pub(crate) fn changeable(path: &str) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(system) = super::win_dir(true) else {
        return false;
    };
    let file = system.join("Tasks").join(path.trim_start_matches('\\'));
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(file);
    !matches!(opened, Err(error) if error.kind() == io::ErrorKind::PermissionDenied)
}
