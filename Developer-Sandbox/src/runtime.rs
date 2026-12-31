//! The container runtime `buildah` runs a `RUN` step by, in a container
//! that may make none.
//!
//! `buildah` hands a step to an OCI runtime: a program it calls as
//! `create`, `start`, `state`, `kill` and `delete`, with a bundle whose
//! `config.json` says what to run. An ordinary one makes namespaces and
//! mounts, which a Diverge container may not. This one runs the step
//! under `proot`, which has a process see another root by following its
//! system calls, and asks for no privilege.
//!
//! It is this same program, called by the name [`CALLED`], which the
//! image links to it and names as `BUILDAH_RUNTIME`.
//!
//! The rules:
//!
//! 1. **`create` starts the step's keeper and returns.** The keeper is a
//!    process in a session of its own, which waits for `start`. It is
//!    left by `create` to `buildah`'s runner, which waits for it and
//!    reads the step's exit code from it.
//! 2. **The step runs as the Containerfile says**: its command, its
//!    environment and no other, its directory, its `USER` and groups.
//! 3. **It sees the image's files, and these besides**: `/proc`, `/dev`
//!    and `/sys`, which are the sandbox's own, and every directory or
//!    file the bundle binds in. A `tmpfs` is an empty directory. The
//!    network is the sandbox's own. What is bound in read-only is not
//!    kept from being written to, which `proot` has no way to do.
//! 4. **Nothing of a step outlives it.** When its command ends, or it is
//!    killed, every process it left is killed.
//! 5. **Nor `buildah`.** The keeper watches the runner, and where that is
//!    gone, however it went, ends the step as a `kill` does, and removes
//!    what `delete` would have: nobody is left to call it.
//! 6. **A user other than root can reach what it is run on**: the
//!    sandbox's folders above an image's files are made passable. Their
//!    contents keep their own modes.
//!
//! It confines nothing: a step is run by whoever may run any command in
//! the sandbox, as one was before.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The name this program is called by as the runtime.
pub const CALLED: &str = "sandbox-runtime";

/// What a step is to be, of a bundle's `config.json`.
#[derive(Debug, Deserialize)]
struct Config {
    root: Root,
    process: Process,
    #[serde(default)]
    mounts: Vec<Mount>,
}

/// The image's files.
#[derive(Debug, Deserialize)]
struct Root {
    path: PathBuf,
}

/// The step's command.
#[derive(Debug, Deserialize)]
struct Process {
    #[serde(default)]
    terminal: bool,
    #[serde(default)]
    user: User,
    args: Vec<String>,
    #[serde(default)]
    env: Vec<String>,
    cwd: String,
}

/// Whom it runs as.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    #[serde(default)]
    uid: u32,
    #[serde(default)]
    gid: u32,
    #[serde(default)]
    umask: Option<u32>,
    #[serde(default)]
    additional_gids: Vec<u32>,
}

/// One thing mounted into the step.
#[derive(Debug, Deserialize)]
struct Mount {
    destination: String,
    #[serde(default)]
    source: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    options: Vec<String>,
}

/// Whether `path` is `/proc`, `/dev` or `/sys`, or beneath one: the
/// sandbox's own are there whole.
fn kernels(path: &str) -> bool {
    ["/proc", "/dev", "/sys"].iter().any(|kernel| path.strip_prefix(kernel).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

/// Rule 3: what is bound in beside the kernel's own, each as where it is
/// and where the step finds it. A `tmpfs` is the next directory beneath
/// `empty`, which is not made here.
fn bound(mounts: &[Mount], empty: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let mut bound = Vec::new();
    for mount in mounts {
        if kernels(&mount.destination) && mount.kind != "bind" && !mount.options.iter().any(|option| option == "bind" || option == "rbind") {
            continue;
        }
        let from = match mount.kind.as_str() {
            _ if mount.options.iter().any(|option| option == "bind" || option == "rbind") => PathBuf::from(&mount.source),
            "bind" => PathBuf::from(&mount.source),
            "tmpfs" => empty.join(bound.len().to_string()),
            kind => return Err(format!("a step in this sandbox can have nothing mounted at {} of the type {kind:?}: only a directory or a file bound in, and a tmpfs", mount.destination)),
        };
        // `proot` reads a binding up to its colon.
        if from.to_string_lossy().contains(':') || mount.destination.contains(':') {
            return Err(format!("a step in this sandbox can have nothing mounted from or at a path with a colon in it, as {} at {}", from.display(), mount.destination));
        }
        bound.push((from, mount.destination.clone()));
    }
    Ok(bound)
}

/// The arguments `proot` is run with.
fn arguments(root: &Path, bound: &[(PathBuf, String)], process: &Process) -> Vec<String> {
    let mut arguments = vec!["--kill-on-exit".to_string(), "-r".to_string(), root.to_string_lossy().into_owned()];
    for kernel in ["/proc", "/dev", "/sys"] {
        arguments.extend(["-b".to_string(), kernel.to_string()]);
    }
    for (from, at) in bound {
        arguments.extend(["-b".to_string(), format!("{}:{at}", from.display())]);
    }
    arguments.extend(["-w".to_string(), process.cwd.clone()]);
    arguments.extend(process.args.iter().cloned());
    arguments
}

/// How the runtime was called: what it is to do, of which container, and
/// the two options of `create` it reads.
#[derive(Debug, Default, PartialEq, Eq)]
struct Call {
    command: String,
    id: String,
    bundle: Option<String>,
    pid_file: Option<String>,
    /// What follows the container's id: a signal.
    rest: Vec<String>,
}

/// The options that take a value, as the next argument.
const VALUED: [&str; 7] = ["--bundle", "-b", "--pid-file", "--root", "--log", "--log-format", "--console-socket"];

/// The arguments, read.
fn call(arguments: impl IntoIterator<Item = String>) -> Call {
    let mut call = Call::default();
    let mut words = Vec::new();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if !argument.starts_with('-') {
            words.push(argument);
            continue;
        }
        let (name, value) = match argument.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None if VALUED.contains(&argument.as_str()) => (argument, arguments.next()),
            None => (argument, None),
        };
        match name.as_str() {
            "--bundle" | "-b" => call.bundle = value,
            "--pid-file" => call.pid_file = value,
            _ => {}
        }
    }
    let mut words = words.into_iter();
    call.command = words.next().unwrap_or_default();
    call.id = words.next().unwrap_or_default();
    call.rest = words.collect();
    call
}

/// Whether `id` can name a folder.
fn nameable(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.contains('/') && !id.contains('\0')
}

#[cfg(target_os = "linux")]
pub use linux::main;

/// The runtime itself, which only Linux has the calls for.
#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    use std::process::Command;

    use super::*;
    use crate::paths;

    /// `proot`, where the image has it.
    const PROOT: &str = "/usr/local/bin/proot";

    /// The keeper's own command, which `create` calls.
    const KEEP: &str = "keep";

    /// The runtime, called: its exit code.
    pub fn main(arguments: impl IntoIterator<Item = String>) -> i32 {
        let call = call(arguments);
        let done = if !nameable(&call.id) {
            Err(format!("{CALLED} takes a command and a container's id"))
        } else {
            match call.command.as_str() {
                "create" => create(&call),
                KEEP => return keep(&call),
                "start" => std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(folder(&call.id).join("go")).and_then(|mut go| std::io::Write::write_all(&mut go, b"g")).map_err(|error| format!("the step could not be started: {error}")),
                "state" => state(&call.id),
                "kill" => kill(&call.id),
                "delete" => kill(&call.id).and_then(|()| match std::fs::remove_dir_all(folder(&call.id)) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("the step's folder could not be removed: {error}")),
                    _ => Ok(()),
                }),
                other => Err(format!("{CALLED} has no command {other:?}")),
            }
        };
        match done {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("{CALLED}: {why}");
                1
            }
        }
    }

    /// Where what is known of the step `id` is.
    fn folder(id: &str) -> PathBuf {
        Path::new(paths::STEPS).join(id)
    }

    /// The bundle's config.
    fn read(bundle: &Path) -> Result<Config, String> {
        let text = std::fs::read(bundle.join("config.json")).map_err(|error| format!("the bundle's config.json could not be read: {error}"))?;
        serde_json::from_slice(&text).map_err(|error| format!("the bundle's config.json does not read: {error}"))
    }

    /// `create`: rule 1.
    fn create(call: &Call) -> Result<(), String> {
        let bundle = PathBuf::from(call.bundle.as_deref().ok_or("`create` takes a bundle")?);
        if read(&bundle)?.process.terminal {
            return Err("a step in this sandbox can have no terminal".to_string());
        }
        let folder = folder(&call.id);
        std::fs::create_dir_all(&folder).map_err(|error| format!("the step's folder could not be made: {error}"))?;
        let go = CString::new(folder.join("go").as_os_str().as_bytes()).map_err(|error| error.to_string())?;
        // SAFETY: a path that ends in a NUL, and a mode.
        if unsafe { libc::mkfifo(go.as_ptr(), 0o600) } != 0 {
            return Err(format!("the step could not be made ready: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: takes nothing, and cannot fail.
        let runner = unsafe { libc::getppid() };
        let mut keeper = Command::new("/proc/self/exe");
        keeper.arg0(CALLED).args([KEEP, &call.id, &runner.to_string()]).arg("--bundle").arg(&bundle).current_dir("/");
        // SAFETY: `setsid` is safe between a fork and an exec.
        unsafe {
            keeper.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let keeper = keeper.spawn().map_err(|error| format!("the step could not be made ready: {error}"))?;
        let written = std::fs::write(folder.join("pid"), keeper.id().to_string()).and_then(|()| match &call.pid_file {
            Some(file) => std::fs::write(file, keeper.id().to_string()),
            None => Ok(()),
        });
        written.map_err(|error| format!("the step's process could not be recorded: {error}"))
    }

    /// The keeper's process, where it is alive: a process that has ended
    /// and is not waited for yet is not.
    fn alive(id: &str) -> Option<i32> {
        let pid: i32 = std::fs::read_to_string(folder(id).join("pid")).ok()?.trim().parse().ok()?;
        let state = stat(pid)?.0;
        (state != 'Z' && state != 'X').then_some(pid)
    }

    /// The state of the process `pid`, and its parent.
    fn stat(pid: i32) -> Option<(char, i32)> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name between the brackets may hold anything.
        let mut after = stat.rsplit_once(')')?.1.split_whitespace();
        Some((after.next()?.chars().next()?, after.next()?.parse().ok()?))
    }

    /// `state`.
    fn state(id: &str) -> Result<(), String> {
        let folder = folder(id);
        let pid: i32 = std::fs::read_to_string(folder.join("pid")).ok().and_then(|pid| pid.trim().parse().ok()).ok_or_else(|| format!("there is no step {id}"))?;
        let status = match (alive(id), folder.join("running").exists()) {
            (None, _) => "stopped",
            (Some(_), true) => "running",
            (Some(_), false) => "created",
        };
        println!("{}", serde_json::json!({ "ociVersion": "1.0.2", "id": id, "status": status, "pid": pid, "bundle": folder }));
        Ok(())
    }

    /// `kill`, whatever the signal: the keeper is told, and ends the step
    /// by rule 4. One that has ended is nothing to kill.
    fn kill(id: &str) -> Result<(), String> {
        if let Some(pid) = alive(id) {
            // SAFETY: two integers.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        Ok(())
    }

    /// The keeper: it waits for `start`, runs the step, and ends with its
    /// exit code.
    fn keep(call: &Call) -> i32 {
        match kept(call) {
            Ok(code) => code,
            Err(why) => {
                eprintln!("{CALLED}: {why}");
                126
            }
        }
    }

    /// A call's file descriptor, or why there is none.
    fn opened(fd: libc::c_long) -> Result<OwnedFd, String> {
        let fd = i32::try_from(fd).unwrap_or(-1);
        if fd < 0 {
            return Err(format!("the step cannot be watched: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: a descriptor the kernel has just given, and nothing else has.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Wait until one of `on` can be read, and answer which can.
    fn wait<const N: usize>(on: [&OwnedFd; N]) -> [bool; N] {
        let mut asked = on.map(|fd| libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 });
        // SAFETY: the array and its length.
        unsafe { libc::poll(asked.as_mut_ptr(), N as libc::nfds_t, -1) };
        asked.map(|asked| asked.revents != 0)
    }

    /// See [`keep`].
    fn kept(call: &Call) -> Result<i32, String> {
        let runner: i32 = call.rest.first().and_then(|runner| runner.parse().ok()).ok_or("the keeper takes the runner's process")?;
        let bundle = PathBuf::from(call.bundle.as_deref().ok_or("the keeper takes a bundle")?);
        let config = read(&bundle)?;
        let folder = folder(&call.id);
        // SAFETY: a signal set of this function's own, made empty and then
        // filled; the calls take it, and flags.
        let told = unsafe {
            // Rule 4: what the step leaves comes to this process.
            libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
            let mut signals: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut signals);
            for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGCHLD] {
                libc::sigaddset(&mut signals, signal);
            }
            libc::sigprocmask(libc::SIG_BLOCK, &signals, std::ptr::null_mut());
            opened(libc::signalfd(-1, &signals, libc::SFD_CLOEXEC).into())?
        };
        // Rule 5. One that cannot be watched is gone already.
        // SAFETY: a process and no flags.
        let Ok(runner) = opened(unsafe { libc::syscall(libc::SYS_pidfd_open, runner, 0) }) else {
            return Ok(137);
        };
        // Opened to be written too, so that it is no end of file before `start`.
        let go: OwnedFd = std::fs::OpenOptions::new().read(true).write(true).open(folder.join("go")).map_err(|error| format!("the step cannot be waited for: {error}"))?.into();
        let [signalled, gone, _] = wait([&told, &runner, &go]);
        if gone {
            let _ = std::fs::remove_dir_all(&folder);
        }
        if signalled || gone {
            return Ok(137);
        }
        let mut step = step(&config, &bundle, &folder)?.spawn().map_err(|error| format!("proot could not be started: {error}"))?;
        std::fs::write(folder.join("running"), "").map_err(|error| format!("the step could not be recorded: {error}"))?;
        let code = loop {
            let [signalled, gone, ..] = wait([&told, &runner]);
            if gone {
                clear();
                let _ = std::fs::remove_dir_all(&folder);
                return Ok(137);
            }
            if signalled && signal(&told) != libc::SIGCHLD {
                break 137;
            }
            if let Some(status) = step.try_wait().map_err(|error| format!("the step could not be waited for: {error}"))? {
                break status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
            }
        };
        clear();
        Ok(code)
    }

    /// The signal `told` has.
    fn signal(told: &OwnedFd) -> i32 {
        // SAFETY: a structure of integers, and its length.
        unsafe {
            let mut signal: libc::signalfd_siginfo = std::mem::zeroed();
            libc::read(told.as_raw_fd(), (&raw mut signal).cast(), size_of::<libc::signalfd_siginfo>());
            signal.ssi_signo as i32
        }
    }

    /// Rule 4: every process beneath this one killed, until there is none.
    fn clear() {
        // SAFETY: takes nothing.
        let own = unsafe { libc::getpid() };
        loop {
            let parents: HashMap<i32, i32> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok()).filter_map(|pid| Some((pid, stat(pid)?.1))).collect();
            for pid in parents.keys() {
                let mut above = parents.get(pid);
                while let Some(parent) = above {
                    if *parent == own {
                        // SAFETY: two integers.
                        unsafe { libc::kill(*pid, libc::SIGKILL) };
                        break;
                    }
                    above = parents.get(parent);
                }
            }
            // Wait for one to end, and look again. None left is an error.
            // SAFETY: no status is asked for.
            if unsafe { libc::waitpid(-1, std::ptr::null_mut(), 0) } < 0 {
                return;
            }
        }
    }

    /// The step's command: rules 2, 3 and 6.
    fn step(config: &Config, bundle: &Path, folder: &Path) -> Result<Command, String> {
        let process = &config.process;
        let root = bundle.join(&config.root.path);
        let empty = folder.join("empty");
        let bound = bound(&config.mounts, &empty)?;
        for (from, _) in bound.iter().filter(|(from, _)| from.starts_with(&empty)) {
            std::fs::create_dir_all(from).and_then(|()| std::fs::set_permissions(from, std::fs::Permissions::from_mode(0o1777))).map_err(|error| format!("a step's tmpfs could not be made: {error}"))?;
        }
        passable(bundle);
        for path in std::iter::once(&root).chain(bound.iter().map(|(from, _)| from)) {
            passable(path);
        }
        let mut command = Command::new(PROOT);
        command.args(arguments(&root, &bound, process)).env_clear().envs(process.env.iter().filter_map(|variable| variable.split_once('='))).current_dir("/");
        let user = &process.user;
        let (uid, gid, umask) = (user.uid, user.gid, user.umask);
        let groups: Vec<libc::gid_t> = std::iter::once(gid).chain(user.additional_gids.iter().copied()).collect();
        // SAFETY: between the fork and the exec, only system calls, on
        // memory that was allocated before.
        unsafe {
            command.pre_exec(move || {
                let mut none: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut none);
                libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
                if let Some(umask) = umask {
                    libc::umask(umask as libc::mode_t);
                }
                if libc::setgroups(groups.len() as _, groups.as_ptr()) != 0 || libc::setgid(gid) != 0 || libc::setuid(uid) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(command)
    }

    /// Rule 6: every folder above `path` that is the sandbox's own, or
    /// `buildah`'s for this step, made passable. One that cannot be is
    /// left as it is, and is the step's own failure to say.
    fn passable(path: &Path) {
        for folder in path.ancestors() {
            let own = folder.starts_with(paths::SANDBOX) || folder.starts_with("/var/tmp");
            if !own || folder == Path::new("/var/tmp") {
                continue;
            }
            if let Ok(known) = std::fs::metadata(folder)
                && known.is_dir()
                && known.permissions().mode() & 0o011 != 0o011
                && folder != path
            {
                let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(known.permissions().mode() | 0o011));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(mounts: serde_json::Value) -> Config {
        serde_json::from_value(json!({
            "ociVersion": "1.2.0",
            "process": { "user": { "uid": 1000, "gid": 1001, "umask": 18, "additionalGids": [7] }, "args": ["/bin/sh", "-c", "id"], "env": ["PATH=/bin", "A=b=c"], "cwd": "/home/bob", "capabilities": {} },
            "root": { "path": "/s/rootfs" },
            "mounts": mounts,
            "linux": {},
        }))
        .expect("a config")
    }

    #[test]
    fn a_step_is_read() {
        let config = config(json!([
            { "destination": "/proc", "type": "proc", "source": "proc" },
            { "destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid"] },
            { "destination": "/dev/shm", "type": "tmpfs", "source": "shm" },
            { "destination": "/sys", "type": "sysfs", "source": "sysfs" },
            { "destination": "/etc/hosts", "type": "bind", "source": "/b/hosts", "options": ["rbind", "ro"] },
            { "destination": "/scratch", "type": "tmpfs", "source": "tmpfs" },
            { "destination": "/cache", "type": "none", "source": "/c", "options": ["rbind", "rw"] },
        ]));
        assert_eq!((config.process.user.uid, config.process.user.gid, config.process.user.umask, config.process.user.additional_gids.as_slice(), config.process.terminal), (1000, 1001, Some(18), [7].as_slice(), false));
        let bound = bound(&config.mounts, Path::new("/e")).expect("they can all be bound");
        assert_eq!(bound.iter().map(|(from, at)| (from.to_string_lossy().replace('\\', "/"), at.as_str())).collect::<Vec<_>>(), [("/b/hosts".to_string(), "/etc/hosts"), ("/e/1".to_string(), "/scratch"), ("/c".to_string(), "/cache")]);
        let bound = [(PathBuf::from("/b/hosts"), "/etc/hosts".to_string())];
        assert_eq!(arguments(&config.root.path, &bound, &config.process), ["--kill-on-exit", "-r", "/s/rootfs", "-b", "/proc", "-b", "/dev", "-b", "/sys", "-b", "/b/hosts:/etc/hosts", "-w", "/home/bob", "/bin/sh", "-c", "id"]);
    }

    #[test]
    fn what_cannot_be_mounted_is_said() {
        let refused = |mount: serde_json::Value| bound(&config(json!([mount])).mounts, Path::new("/e")).expect_err("refused");
        assert!(refused(json!({ "destination": "/m", "type": "overlay", "source": "overlay" })).contains("overlay"));
        assert!(refused(json!({ "destination": "/m", "type": "bind", "source": "/a:b" })).contains("colon"));
        // Only the kernel's own folders are the sandbox's.
        assert!(kernels("/dev") && kernels("/dev/shm") && !kernels("/devel") && !kernels("/etc/dev"));
    }

    #[test]
    fn how_buildah_calls_it() {
        let read = |arguments: &[&str]| call(arguments.iter().map(ToString::to_string));
        assert_eq!(read(&["create", "--bundle", "/b", "--pid-file", "/b/pid", "--no-new-keyring", "buildah-1"]), Call { command: "create".to_string(), id: "buildah-1".to_string(), bundle: Some("/b".to_string()), pid_file: Some("/b/pid".to_string()), rest: Vec::new() });
        assert_eq!(read(&["--root=/r", "kill", "buildah-1", "SIGKILL"]), Call { command: "kill".to_string(), id: "buildah-1".to_string(), rest: vec!["SIGKILL".to_string()], ..Call::default() });
        for id in ["", ".", "..", "a/b"] {
            assert!(!nameable(id), "{id}");
        }
    }
}
