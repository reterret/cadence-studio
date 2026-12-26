//! Fixed coding-agent metadata and nonblocking detection/terminal launching.
//!
//! The UI receives all outcomes through [`AgentEvent`] channels. Only the six
//! commands in [`AGENTS`] can be run. Every executable is canonicalized and
//! resolved outside the selected workspace before detection or launch.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum time allowed for one agent's `--version` detection.
pub const DETECTION_TIMEOUT: Duration = Duration::from_secs(4);

const DETECTION_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_DETECTION_OUTPUT_BYTES: u64 = 16 * 1024;
#[cfg(any(windows, unix))]
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(1);
#[cfg(any(windows, unix))]
const CLEANUP_POLL_INTERVAL: Duration = Duration::from_millis(10);

#[cfg(target_os = "windows")]
const WINDOWS_EXECUTABLE_EXTENSIONS: [&str; 4] = [".EXE", ".CMD", ".BAT", ".COM"];
#[cfg(not(target_os = "windows"))]
const DEFAULT_EXECUTABLE_EXTENSIONS: [&str; 1] = [""];

/// An agent supported by Cadence Studio.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AgentId {
    Antigravity,
    Codex,
    ClaudeCode,
    OpenCode,
    Cline,
    Vibe,
}

impl AgentId {
    /// All supported agents, in display order.
    pub const ALL: [Self; 6] = [
        Self::Antigravity,
        Self::Codex,
        Self::ClaudeCode,
        Self::OpenCode,
        Self::Cline,
        Self::Vibe,
    ];

    /// Returns this agent's immutable metadata.
    pub fn metadata(self) -> &'static AgentMetadata {
        match self {
            Self::Antigravity => &AGENTS[0],
            Self::Codex => &AGENTS[1],
            Self::ClaudeCode => &AGENTS[2],
            Self::OpenCode => &AGENTS[3],
            Self::Cline => &AGENTS[4],
            Self::Vibe => &AGENTS[5],
        }
    }

    /// Returns the fixed executable name for this agent.
    pub fn command(self) -> &'static str {
        self.metadata().command
    }

    /// Returns the human-readable agent name.
    pub fn display_name(self) -> &'static str {
        self.metadata().display_name
    }
}

/// Immutable information displayed by the agent picker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AgentMetadata {
    pub id: AgentId,
    pub display_name: &'static str,
    pub command: &'static str,
    pub description: &'static str,
    pub docs_url: &'static str,
}

/// Static metadata for exactly the six supported agents.
pub static AGENTS: [AgentMetadata; 6] = [
    AgentMetadata {
        id: AgentId::Antigravity,
        display_name: "Antigravity",
        command: "agy",
        description: "Google's agent-first IDE and CLI.",
        docs_url: "https://antigravity.google/docs/cli/",
    },
    AgentMetadata {
        id: AgentId::Codex,
        display_name: "OpenAI Codex",
        command: "codex",
        description: "OpenAI's terminal coding agent.",
        docs_url: "https://developers.openai.com/codex/cli",
    },
    AgentMetadata {
        id: AgentId::ClaudeCode,
        display_name: "Claude Code",
        command: "claude",
        description: "Anthropic's terminal coding assistant.",
        docs_url: "https://code.claude.com/docs/en/cli-reference",
    },
    AgentMetadata {
        id: AgentId::OpenCode,
        display_name: "OpenCode",
        command: "opencode",
        description: "Open-source terminal coding agent.",
        docs_url: "https://opencode.ai/docs/cli/",
    },
    AgentMetadata {
        id: AgentId::Cline,
        display_name: "Cline",
        command: "cline",
        description: "Autonomous coding for your editor and terminal.",
        docs_url: "https://docs.cline.bot/cli/cli-reference",
    },
    AgentMetadata {
        id: AgentId::Vibe,
        display_name: "Mistral Vibe",
        command: "vibe",
        description: "Mistral's terminal coding agent.",
        docs_url: "https://docs.mistral.ai/vibe/code/cli",
    },
];

/// The outcome of running an agent's fixed `--version` command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DetectionResult {
    Installed { version: String },
    Missing,
    Error(String),
}

/// The outcome of asking the platform to open an agent terminal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchResult {
    Launched,
    Error(String),
}

/// Background completion events consumed by the UI.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentEvent {
    DetectionFinished {
        id: AgentId,
        result: DetectionResult,
    },
    LaunchFinished {
        id: AgentId,
        result: LaunchResult,
    },
}

/// Detects all six agents concurrently on background threads.
///
/// The selected workspace and everything inside it are excluded from executable
/// resolution. The receiver yields one event per agent and closes after all
/// workers finish.
pub fn detect_all_agents(workspace: &Path) -> Receiver<AgentEvent> {
    let workspace = workspace.to_path_buf();
    let (sender, receiver) = mpsc::channel();
    for id in AgentId::ALL {
        let worker_sender = sender.clone();
        let worker_workspace = workspace.clone();
        thread::spawn(move || detect_on_thread(id, &worker_workspace, worker_sender));
    }
    drop(sender);
    receiver
}

/// Opens a new interactive agent terminal on a background thread.
///
/// `workspace` must identify an existing directory. The receiver yields one
/// [`AgentEvent::LaunchFinished`] after the terminal process is spawned or an
/// error occurs. No agent process is launched by validation failures.
pub fn launch_agent<P: AsRef<Path>>(id: AgentId, workspace: P) -> Receiver<AgentEvent> {
    let workspace = workspace.as_ref().to_path_buf();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        match launch_blocking(id, &workspace) {
            Ok(mut child) => {
                let _ = sender.send(AgentEvent::LaunchFinished {
                    id,
                    result: LaunchResult::Launched,
                });
                // Reap the launcher/terminal process without blocking the UI.
                let _ = child.wait();
            }
            Err(message) => {
                let _ = sender.send(AgentEvent::LaunchFinished {
                    id,
                    result: LaunchResult::Error(message),
                });
            }
        }
    });
    receiver
}

/// Checks that a launch workspace is an existing directory.
pub fn validate_workspace(workspace: &Path) -> Result<(), String> {
    if workspace.as_os_str().is_empty() {
        return Err("workspace path is empty".to_owned());
    }

    let metadata = fs::metadata(workspace).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            format!("workspace does not exist: {}", workspace.display())
        } else {
            format!("cannot access workspace {}: {error}", workspace.display())
        }
    })?;

    if metadata.is_dir() {
        Ok(())
    } else {
        Err(format!(
            "workspace is not a directory: {}",
            workspace.display()
        ))
    }
}

fn canonical_workspace(workspace: &Path) -> Result<PathBuf, String> {
    validate_workspace(workspace)?;
    let canonical = fs::canonicalize(workspace).map_err(|error| {
        format!(
            "cannot canonicalize workspace {}: {error}",
            workspace.display()
        )
    })?;
    if canonical.is_absolute() && canonical.is_dir() {
        Ok(canonical)
    } else {
        Err(format!(
            "workspace is not an absolute directory: {}",
            workspace.display()
        ))
    }
}

fn launch_blocking(id: AgentId, workspace: &Path) -> Result<Child, String> {
    let workspace = canonical_workspace(workspace)?;
    let executable = resolve_executable(id, &workspace)?.ok_or_else(|| {
        format!(
            "no trusted absolute executable found for {} outside the selected workspace",
            id.display_name()
        )
    })?;
    spawn_resolved_terminal(id, &workspace, &executable)
}

fn resolve_executable(id: AgentId, workspace: &Path) -> Result<Option<PathBuf>, String> {
    let current_dir = env::current_dir()
        .map_err(|error| format!("cannot determine the current directory: {error}"))?;
    resolve_executable_from_roots(
        id.command(),
        workspace,
        &current_dir,
        &platform_search_roots(id),
        platform_extensions(),
    )
}

/// Resolves only direct children of the explicit roots. Relative and empty
/// roots are ignored before canonicalization, so they cannot become trusted by
/// virtue of the process's current directory.
fn resolve_executable_from_roots(
    command: &str,
    workspace: &Path,
    current_dir: &Path,
    search_roots: &[PathBuf],
    extensions: &[&str],
) -> Result<Option<PathBuf>, String> {
    if command.is_empty() || Path::new(command).components().count() != 1 {
        return Err("executable name must be one nonempty path component".to_owned());
    }

    let workspace = canonical_workspace(workspace)?;
    let current_dir = fs::canonicalize(current_dir)
        .map_err(|error| format!("cannot canonicalize the current directory: {error}"))?;
    if !current_dir.is_dir() {
        return Err("the current directory is not a directory".to_owned());
    }

    for root in search_roots {
        if root.as_os_str().is_empty() || !root.is_absolute() {
            continue;
        }
        let Ok(root) = fs::canonicalize(root) else {
            continue;
        };
        if !root.is_dir() || root == current_dir || root.starts_with(&workspace) {
            continue;
        }

        for extension in extensions {
            let candidate = root.join(format!("{command}{extension}"));
            let Ok(candidate) = fs::canonicalize(candidate) else {
                continue;
            };
            if !candidate.is_absolute() || !is_executable_file(&candidate) {
                continue;
            }
            if candidate.starts_with(&workspace)
                || candidate.parent() == Some(current_dir.as_path())
            {
                continue;
            }
            return Ok(Some(candidate));
        }
    }

    Ok(None)
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(target_os = "windows")]
fn platform_extensions() -> &'static [&'static str] {
    &WINDOWS_EXECUTABLE_EXTENSIONS
}

#[cfg(not(target_os = "windows"))]
fn platform_extensions() -> &'static [&'static str] {
    &DEFAULT_EXECUTABLE_EXTENSIONS
}

fn absolute_env(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
}

#[cfg(target_os = "windows")]
const WINDOWS_COMMON_USER_DIRECTORIES: &[&str] = &[
    r".local\bin",
    r"AppData\Roaming\npm",
    r"AppData\Local\npm",
    r"AppData\Roaming\Python\Scripts",
];

#[cfg(target_os = "windows")]
fn windows_program_directories(id: AgentId) -> &'static [&'static str] {
    match id {
        AgentId::Antigravity => &["Antigravity", r"Antigravity\bin"],
        AgentId::Codex => &["Codex", r"OpenAI\Codex", "codex"],
        AgentId::ClaudeCode => &["Claude", "Claude Code", "ClaudeCode"],
        AgentId::OpenCode => &["OpenCode", "opencode"],
        AgentId::Cline => &["Cline"],
        AgentId::Vibe => &["Mistral Vibe", "Vibe"],
    }
}

#[cfg(target_os = "windows")]
fn windows_user_directories(id: AgentId) -> &'static [&'static str] {
    match id {
        AgentId::Antigravity => &[
            r".antigravity\bin",
            r".antigravity",
            r"AppData\Local\Programs\Antigravity",
            r"AppData\Local\Programs\Antigravity\bin",
        ],
        AgentId::Codex => &[
            r".codex\bin",
            r".codex",
            r"AppData\Local\Programs\Codex",
            r"AppData\Local\Programs\OpenAI\Codex",
        ],
        AgentId::ClaudeCode => &[
            r".claude\bin",
            r".claude\local",
            r".claude",
            r"AppData\Local\Programs\Claude",
        ],
        AgentId::OpenCode => &[
            r".opencode\bin",
            r".opencode",
            r"AppData\Local\Programs\OpenCode",
        ],
        AgentId::Cline => &[r".cline\bin", r".cline", r"AppData\Local\Programs\Cline"],
        AgentId::Vibe => &[
            r".vibe\bin",
            r".vibe",
            r"AppData\Local\Programs\Mistral Vibe",
            r"AppData\Roaming\Python\Scripts",
        ],
    }
}

#[cfg(target_os = "windows")]
fn platform_search_roots(id: AgentId) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    // Explicit machine-wide locations precede user locations and PATH.
    if let Some(system_root) = absolute_env("SystemRoot") {
        roots.push(system_root.join("System32"));
    }
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = absolute_env(variable) {
            for directory in windows_program_directories(id).iter().copied() {
                roots.push(base.join(directory));
            }
        }
    }
    if let Some(base) = absolute_env("LocalAppData") {
        for directory in windows_program_directories(id).iter().copied() {
            roots.push(base.join("Programs").join(directory));
        }
        roots.push(base.join("npm"));
    }
    if let Some(base) = absolute_env("AppData") {
        roots.push(base.join("npm"));
        roots.push(base.join("Python").join("Scripts"));
    }
    if let Some(base) = absolute_env("UserProfile") {
        for directory in windows_user_directories(id).iter().copied() {
            roots.push(base.join(directory));
        }
        for directory in WINDOWS_COMMON_USER_DIRECTORIES.iter().copied() {
            roots.push(base.join(directory));
        }
    }

    // Absolute PATH entries are a fallback; the resolver rejects empty,
    // relative, current-directory, and workspace entries.
    if let Some(path) = env::var_os("PATH") {
        roots.extend(env::split_paths(&path));
    }
    roots
}

#[cfg(not(target_os = "windows"))]
fn unix_user_directories(id: AgentId) -> &'static [&'static str] {
    match id {
        AgentId::Antigravity => &[".antigravity/bin"],
        AgentId::Codex => &[".codex/bin"],
        AgentId::ClaudeCode => &[".claude/bin", ".claude/local"],
        AgentId::OpenCode => &[".opencode/bin"],
        AgentId::Cline => &[".cline/bin"],
        AgentId::Vibe => &[".vibe/bin"],
    }
}

#[cfg(not(target_os = "windows"))]
fn platform_search_roots(id: AgentId) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = [
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/opt/homebrew/bin",
        "/opt/local/bin",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();

    if let Some(home) = absolute_env("HOME") {
        for directory in unix_user_directories(id).iter().copied() {
            roots.push(home.join(directory));
        }
        roots.push(home.join(".local/bin"));
    }
    if let Some(path) = env::var_os("PATH") {
        roots.extend(env::split_paths(&path));
    }
    roots
}

fn detect_on_thread(id: AgentId, workspace: &Path, sender: Sender<AgentEvent>) {
    let result = detect_blocking(id, workspace);
    let _ = sender.send(AgentEvent::DetectionFinished { id, result });
}

fn detect_blocking(id: AgentId, workspace: &Path) -> DetectionResult {
    let workspace = match canonical_workspace(workspace) {
        Ok(workspace) => workspace,
        Err(error) => return DetectionResult::Error(error),
    };
    let executable = match resolve_executable(id, &workspace) {
        Ok(Some(executable)) => executable,
        Ok(None) => return DetectionResult::Missing,
        Err(error) => return DetectionResult::Error(error),
    };
    let detection_dir = match detection_working_directory(&workspace) {
        Ok(directory) => directory,
        Err(error) => return DetectionResult::Error(error),
    };
    let mut process = match detection_command(&executable, &detection_dir) {
        Ok(process) => process,
        Err(error) => return DetectionResult::Error(error),
    };
    process
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) => {
            return DetectionResult::Error(format!(
                "failed to run {} --version: {error}",
                id.command()
            ));
        }
    };

    // Independent reader threads and bounded reads prevent full pipes,
    // inherited handles, or excessive output from blocking the UI worker.
    let stdout = match child.stdout.take() {
        Some(pipe) => read_output(pipe, "stdout"),
        None => {
            kill_and_reap(&mut child);
            return DetectionResult::Error("failed to capture detection stdout".to_owned());
        }
    };
    let stderr = match child.stderr.take() {
        Some(pipe) => read_output(pipe, "stderr"),
        None => {
            kill_and_reap(&mut child);
            return DetectionResult::Error("failed to capture detection stderr".to_owned());
        }
    };

    let deadline = Instant::now() + DETECTION_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    kill_and_reap(&mut child);
                    return DetectionResult::Error(format!(
                        "{} --version timed out after {} seconds",
                        id.command(),
                        DETECTION_TIMEOUT.as_secs()
                    ));
                }
                thread::sleep(DETECTION_POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
            }
            Err(error) => {
                kill_and_reap(&mut child);
                return DetectionResult::Error(format!(
                    "failed to wait for {} --version: {error}",
                    id.command()
                ));
            }
        }
    };

    let stdout = match receive_output(stdout, deadline, "stdout") {
        Ok(bytes) => bytes,
        Err(message) => {
            kill_and_reap(&mut child);
            return DetectionResult::Error(message);
        }
    };
    let stderr = match receive_output(stderr, deadline, "stderr") {
        Ok(bytes) => bytes,
        Err(message) => {
            kill_and_reap(&mut child);
            return DetectionResult::Error(message);
        }
    };
    let _ = child.wait();

    let stdout = decode_output(&stdout);
    let stderr = decode_output(&stderr);
    let combined = combine_output(&stdout, &stderr);

    if status.success() {
        let version = if stdout.is_empty() { stderr } else { stdout };
        return DetectionResult::Installed { version };
    }

    if is_missing(&status, &combined) {
        return DetectionResult::Missing;
    }

    if combined.is_empty() {
        DetectionResult::Error(format!("{} --version exited with {status}", id.command()))
    } else {
        DetectionResult::Error(format!(
            "{} --version exited with {status}: {combined}",
            id.command()
        ))
    }
}

fn detection_working_directory(workspace: &Path) -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    let directory = system32_directory()?;
    #[cfg(not(target_os = "windows"))]
    let directory = PathBuf::from("/");

    detection_directory_outside_workspace(&directory, workspace)
}

fn detection_directory_outside_workspace(
    directory: &Path,
    workspace: &Path,
) -> Result<PathBuf, String> {
    let directory = fs::canonicalize(directory)
        .map_err(|error| format!("cannot canonicalize detection directory: {error}"))?;
    let workspace = canonical_workspace(workspace)?;
    if !directory.is_dir() || !directory.is_absolute() {
        return Err("detection working directory is not an absolute directory".to_owned());
    }
    if directory.starts_with(&workspace) {
        return Err("refusing to run detection inside the selected workspace".to_owned());
    }
    Ok(directory)
}

#[cfg(target_os = "windows")]
fn system32_directory() -> Result<PathBuf, String> {
    let system_root = absolute_env("SystemRoot")
        .ok_or_else(|| "SystemRoot is missing, empty, or relative".to_owned())?;
    let directory = fs::canonicalize(system_root.join("System32"))
        .map_err(|error| format!("cannot canonicalize the System32 directory: {error}"))?;
    if directory.is_absolute() && directory.is_dir() {
        Ok(directory)
    } else {
        Err("System32 is not an absolute directory".to_owned())
    }
}

#[cfg(target_os = "windows")]
fn system32_executable(name: &str) -> Result<PathBuf, String> {
    let executable = fs::canonicalize(system32_directory()?.join(name))
        .map_err(|error| format!("cannot canonicalize System32\\{name}: {error}"))?;
    if executable.is_absolute() && executable.is_file() {
        Ok(executable)
    } else {
        Err(format!("System32\\{name} is not an absolute file"))
    }
}

/// `fs::canonicalize` returns verbatim `\\?\` paths on Windows. Rust accepts
/// them, but `cmd.exe` does not. Keep canonical paths for security comparisons
/// and normalize only the path passed across the command-process boundary.
#[cfg(target_os = "windows")]
fn command_path(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    const VERBATIM: &[u16] = &[92, 92, 63, 92]; // \\?\
    const UNC: &[u16] = &[85, 78, 67, 92]; // UNC\
    if let Some(rest) = wide.strip_prefix(VERBATIM) {
        if let Some(unc) = rest.strip_prefix(UNC) {
            let mut normalized = vec![92, 92];
            normalized.extend_from_slice(unc);
            return PathBuf::from(OsString::from_wide(&normalized));
        }
        return PathBuf::from(OsString::from_wide(rest));
    }
    path.to_path_buf()
}

#[cfg(not(target_os = "windows"))]
fn command_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
fn detection_command(executable: &Path, directory: &Path) -> Result<Command, String> {
    let cmd = command_path(&system32_executable("cmd.exe")?);
    let mut process = Command::new(cmd);
    process
        .args(["/D", "/C"])
        .arg(command_path(executable))
        .arg("--version")
        .current_dir(command_path(directory));
    Ok(process)
}

#[cfg(not(target_os = "windows"))]
fn detection_command(executable: &Path, directory: &Path) -> Result<Command, String> {
    // Direct execution avoids shell resolution of the fixed command name.
    let mut process = Command::new(executable);
    process.arg("--version").current_dir(directory);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = process.process_group(0);
    }
    Ok(process)
}

type OutputReader = Receiver<io::Result<Vec<u8>>>;

fn read_output<R>(pipe: R, stream: &'static str) -> OutputReader
where
    R: Read + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(read_bounded(pipe, stream));
    });
    receiver
}

fn read_bounded<R: Read>(pipe: R, stream: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut limited = pipe.take(MAX_DETECTION_OUTPUT_BYTES + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_DETECTION_OUTPUT_BYTES as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("detection {stream} exceeds the {MAX_DETECTION_OUTPUT_BYTES}-byte limit"),
        ));
    }
    Ok(bytes)
}

fn receive_output(
    reader: OutputReader,
    deadline: Instant,
    stream: &str,
) -> Result<Vec<u8>, String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(format!("timed out reading detection {stream}"));
    }

    match reader.recv_timeout(remaining) {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(error)) => Err(format!("failed to read detection {stream}: {error}")),
        Err(RecvTimeoutError::Timeout) => Err(format!("timed out reading detection {stream}")),
        Err(RecvTimeoutError::Disconnected) => {
            Err(format!("detection {stream} reader stopped unexpectedly"))
        }
    }
}

fn kill_and_reap(child: &mut Child) {
    #[cfg(target_os = "windows")]
    kill_windows_tree(child);
    #[cfg(unix)]
    kill_unix_tree(child);

    // Preserve the original detection error if secondary cleanup fails.
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(target_os = "windows")]
fn kill_windows_tree(child: &Child) {
    let Ok(taskkill) = system32_executable("taskkill.exe") else {
        return;
    };
    let mut process = Command::new(command_path(&taskkill));
    if let Ok(directory) = system32_directory() {
        process.current_dir(directory);
    }
    process
        .arg("/PID")
        .arg(child.id().to_string())
        .args(["/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut cleanup) = process.spawn() {
        let _ = wait_bounded(&mut cleanup, CLEANUP_TIMEOUT);
    }
}

#[cfg(unix)]
fn kill_unix_tree(child: &Child) {
    // detection_command creates a new process group whose PGID is the child's
    // PID. Kill that complete group before the direct child cleanup below.
    let mut process = Command::new("/bin/kill");
    process
        .arg("-KILL")
        .arg(format!("-{}", child.id()))
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Ok(mut cleanup) = process.spawn() {
        let _ = wait_bounded(&mut cleanup, CLEANUP_TIMEOUT);
    }
}

#[cfg(any(windows, unix))]
fn wait_bounded(child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                thread::sleep(CLEANUP_POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn decode_output(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

fn combine_output(stdout: &str, stderr: &str) -> String {
    match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout.to_owned(),
        (true, false) => stderr.to_owned(),
        (false, false) => format!("{stdout}\n{stderr}"),
    }
}

fn is_missing(status: &ExitStatus, output: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let output = output.to_lowercase();
        status.code() == Some(9009)
            || output.contains("command not found")
            || output.contains("not recognized as an internal or external command")
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Unix resolution and direct execution already established existence;
        // an agent's own exit code 127 must not be misreported as Missing.
        let _ = (status, output);
        false
    }
}

#[cfg(target_os = "macos")]
fn spawn_resolved_terminal(
    id: AgentId,
    workspace: &Path,
    _executable: &Path,
) -> Result<Child, String> {
    spawn_terminal(id, workspace)
}

#[cfg(not(target_os = "macos"))]
fn spawn_resolved_terminal(
    id: AgentId,
    workspace: &Path,
    executable: &Path,
) -> Result<Child, String> {
    spawn_terminal(id, workspace, executable)
}

#[cfg(target_os = "windows")]
fn spawn_terminal(id: AgentId, workspace: &Path, executable: &Path) -> Result<Child, String> {
    let cmd = command_path(&system32_executable("cmd.exe")?);
    Command::new(&cmd)
        // `start` opens a new console; the absolute nested cmd `/K` keeps it
        // open after the resolved absolute agent executable exits.
        .args(["/D", "/C", "start", ""])
        .arg(&cmd)
        .args(["/D", "/K"])
        .arg(command_path(executable))
        .current_dir(command_path(workspace))
        .spawn()
        .map_err(|error| {
            format!(
                "failed to open a terminal for {}: {error}",
                id.display_name()
            )
        })
}

#[cfg(target_os = "linux")]
struct TerminalCommand {
    program: &'static str,
    prefix: &'static [&'static str],
}

#[cfg(target_os = "linux")]
const LINUX_TERMINALS: &[TerminalCommand] = &[
    TerminalCommand {
        program: "x-terminal-emulator",
        prefix: &["-e"],
    },
    TerminalCommand {
        program: "gnome-terminal",
        prefix: &["--"],
    },
    TerminalCommand {
        program: "konsole",
        prefix: &["-e"],
    },
    TerminalCommand {
        program: "alacritty",
        prefix: &["-e"],
    },
    TerminalCommand {
        program: "kitty",
        prefix: &["-e"],
    },
    TerminalCommand {
        program: "xterm",
        prefix: &["-e"],
    },
];

#[cfg(target_os = "linux")]
const KEEP_OPEN_SCRIPT: &str = r#""$1"
status=$?
printf '\n[agent exited with status %s; press Enter to close]\n' "$status"
read -r reply
"#;

#[cfg(target_os = "linux")]
fn spawn_terminal(id: AgentId, workspace: &Path, executable: &Path) -> Result<Child, String> {
    let current_dir = env::current_dir()
        .map_err(|error| format!("cannot determine the current directory: {error}"))?;
    let search_roots = platform_search_roots(id);
    for terminal in LINUX_TERMINALS {
        let terminal_executable = match resolve_executable_from_roots(
            terminal.program,
            workspace,
            &current_dir,
            &search_roots,
            &[""],
        ) {
            Ok(Some(executable)) => executable,
            Ok(None) => continue,
            Err(error) => {
                return Err(format!(
                    "cannot resolve terminal emulator {}: {error}",
                    terminal.program
                ));
            }
        };
        let mut process = Command::new(terminal_executable);
        process
            .args(terminal.prefix.iter().copied())
            .arg("/bin/sh")
            .arg("-c")
            .arg(KEEP_OPEN_SCRIPT)
            .arg("cadence-agent")
            .arg(executable)
            .current_dir(workspace);

        match process.spawn() {
            Ok(child) => return Ok(child),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "failed to open {} with {}: {error}",
                    id.display_name(),
                    terminal.program
                ));
            }
        }
    }

    let attempted = LINUX_TERMINALS
        .iter()
        .map(|terminal| terminal.program)
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "no supported terminal emulator found for {} (tried {attempted})",
        id.display_name()
    ))
}

#[cfg(target_os = "macos")]
fn spawn_terminal(id: AgentId, _workspace: &Path) -> Result<Child, String> {
    Err(format!(
        "automatic terminal launching is not supported on macOS; open a new terminal in the workspace and run `{}`",
        id.command()
    ))
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn spawn_terminal(id: AgentId, _workspace: &Path, _executable: &Path) -> Result<Child, String> {
    Err(format!(
        "automatic terminal launching is unsupported on this platform; open a new terminal in the workspace and run `{}`",
        id.command()
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        AGENTS, AgentId, MAX_DETECTION_OUTPUT_BYTES, command_path, decode_output,
        platform_extensions, read_bounded, resolve_executable_from_roots, validate_workspace,
    };
    use std::collections::HashSet;
    use std::fs;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn metadata_has_exactly_six_unique_agents_commands_and_official_urls() {
        const EXPECTED_COMMANDS: [&str; 6] =
            ["agy", "codex", "claude", "opencode", "cline", "vibe"];
        const EXPECTED_URLS: [&str; 6] = [
            "https://antigravity.google/docs/cli/",
            "https://developers.openai.com/codex/cli",
            "https://code.claude.com/docs/en/cli-reference",
            "https://opencode.ai/docs/cli/",
            "https://docs.cline.bot/cli/cli-reference",
            "https://docs.mistral.ai/vibe/code/cli",
        ];

        assert_eq!(AGENTS.len(), 6);
        assert_eq!(AgentId::ALL.len(), 6);
        assert_eq!(
            AGENTS
                .iter()
                .map(|metadata| metadata.id)
                .collect::<HashSet<_>>()
                .len(),
            6
        );
        assert_eq!(
            AGENTS
                .iter()
                .map(|metadata| metadata.command)
                .collect::<HashSet<_>>()
                .len(),
            6
        );

        for (index, metadata) in AGENTS.iter().enumerate() {
            assert_eq!(metadata.id, AgentId::ALL[index]);
            assert_eq!(metadata.command, EXPECTED_COMMANDS[index]);
            assert_eq!(metadata.docs_url, EXPECTED_URLS[index]);
            assert!(metadata.docs_url.starts_with("https://"));
            assert!(!metadata.display_name.is_empty());
            assert!(!metadata.description.is_empty());
        }
    }

    #[test]
    fn metadata_lookup_matches_the_static_table() {
        for id in AgentId::ALL {
            let metadata = id.metadata();
            assert_eq!(metadata.id, id);
            assert_eq!(id.command(), metadata.command);
            assert_eq!(id.display_name(), metadata.display_name);
        }
    }

    #[test]
    fn workspace_validation_accepts_an_existing_directory() {
        let directory = TestDirectory::new();
        assert_eq!(validate_workspace(directory.path()), Ok(()));
    }

    #[test]
    fn workspace_validation_rejects_empty_missing_and_non_directory_paths() {
        let directory = TestDirectory::new();
        let file = directory.path().join("plain-file");
        let missing = directory.path().join("missing");
        fs::write(&file, b"test").expect("create test file");

        assert!(validate_workspace(Path::new("")).is_err());
        assert!(
            validate_workspace(&missing)
                .expect_err("missing workspace should fail")
                .contains("does not exist")
        );
        assert!(
            validate_workspace(&file)
                .expect_err("file workspace should fail")
                .contains("not a directory")
        );
    }

    #[test]
    fn malicious_workspace_codex_is_never_selected_over_trusted_install() {
        let current = TestDirectory::new();
        let workspace = TestDirectory::new();
        let trusted = TestDirectory::new();
        let workspace_bin = workspace.path().join("bin");
        fs::create_dir(&workspace_bin).expect("create workspace bin");

        let fake_current = create_executable(current.path(), "codex");
        let fake_workspace = create_executable(&workspace_bin, "codex");
        let trusted_codex = create_executable(trusted.path(), "codex");
        let roots = vec![
            PathBuf::new(),
            PathBuf::from("relative"),
            current.path().to_path_buf(),
            workspace.path().to_path_buf(),
            workspace_bin.clone(),
            trusted.path().to_path_buf(),
        ];

        let resolved = resolve_executable_from_roots(
            "codex",
            workspace.path(),
            current.path(),
            &roots,
            platform_extensions(),
        )
        .expect("resolution should succeed")
        .expect("trusted codex should be found");

        assert_eq!(
            resolved,
            fs::canonicalize(&trusted_codex).expect("canonicalize trusted codex")
        );
        assert_ne!(
            resolved,
            fs::canonicalize(&fake_workspace).expect("canonicalize workspace codex")
        );
        assert_ne!(
            resolved,
            fs::canonicalize(&fake_current).expect("canonicalize current-directory codex")
        );

        let workspace_only = resolve_executable_from_roots(
            "codex",
            workspace.path(),
            current.path(),
            &[workspace_bin],
            platform_extensions(),
        )
        .expect("excluded roots are not resolver errors");
        assert_eq!(workspace_only, None);
    }

    #[test]
    fn malicious_workspace_terminal_emulator_is_never_selected() {
        let current = TestDirectory::new();
        let workspace = TestDirectory::new();
        let trusted = TestDirectory::new();
        create_plain_executable(current.path(), "x-terminal-emulator");
        create_plain_executable(workspace.path(), "x-terminal-emulator");
        let trusted_terminal = create_plain_executable(trusted.path(), "x-terminal-emulator");
        let roots = vec![
            current.path().to_path_buf(),
            workspace.path().to_path_buf(),
            trusted.path().to_path_buf(),
        ];

        let resolved = resolve_executable_from_roots(
            "x-terminal-emulator",
            workspace.path(),
            current.path(),
            &roots,
            &[""],
        )
        .expect("resolution should succeed")
        .expect("trusted terminal should be found");
        assert_eq!(
            resolved,
            fs::canonicalize(trusted_terminal).expect("canonicalize trusted terminal")
        );

        let workspace_only = resolve_executable_from_roots(
            "x-terminal-emulator",
            workspace.path(),
            current.path(),
            &[workspace.path().to_path_buf()],
            &[""],
        )
        .expect("excluded roots are not resolver errors");
        assert_eq!(workspace_only, None);
    }

    #[test]
    fn command_paths_normalize_only_the_windows_verbatim_prefix() {
        #[cfg(target_os = "windows")]
        {
            assert_eq!(
                command_path(Path::new(r"\\?\C:\Tools\codex.cmd")),
                PathBuf::from(r"C:\Tools\codex.cmd")
            );
            assert_eq!(
                command_path(Path::new(r"\\?\UNC\server\share\codex.cmd")),
                PathBuf::from(r"\\server\share\codex.cmd")
            );
            assert_eq!(
                command_path(Path::new(r"C:\Tools\codex.cmd")),
                PathBuf::from(r"C:\Tools\codex.cmd")
            );
        }
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            command_path(Path::new("/tmp/codex")),
            PathBuf::from("/tmp/codex")
        );
    }

    #[test]
    fn detection_output_is_trimmed() {
        assert_eq!(decode_output(b"  codex 1.2.3\r\n"), "codex 1.2.3");
        assert_eq!(decode_output(b"\n\t"), "");
    }

    #[test]
    fn detection_stdout_and_stderr_are_independently_bounded() {
        let limit = MAX_DETECTION_OUTPUT_BYTES as usize;
        for stream in ["stdout", "stderr"] {
            let exact = read_bounded(Cursor::new(vec![b'x'; limit]), stream)
                .expect("exact-limit output should succeed");
            assert_eq!(exact.len(), limit);

            let error = read_bounded(Cursor::new(vec![b'x'; limit + 1]), stream)
                .expect_err("output over the limit should fail");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert!(error.to_string().contains(stream));
        }
    }

    fn create_plain_executable(directory: &Path, command: &str) -> PathBuf {
        let path = directory.join(command);
        fs::write(&path, b"not executed by resolver tests").expect("create test executable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .expect("mark test executable");
        }
        path
    }

    fn create_executable(directory: &Path, command: &str) -> PathBuf {
        let path = directory.join(format!("{command}{}", platform_extensions()[0]));
        fs::write(&path, b"not executed by resolver tests").expect("create test executable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .expect("mark test executable");
        }
        path
    }

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

            let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cadence-agents-test-{}-{sequence}",
                std::process::id()
            ));
            if path.exists() {
                fs::remove_dir_all(&path).expect("remove stale test directory");
            }
            fs::create_dir(&path).expect("create test directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
