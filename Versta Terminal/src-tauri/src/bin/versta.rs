#[path = "../environment.rs"]
mod environment;

use regex::Regex;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::LazyLock;

const CAPTURE_LIMIT: usize = 64 * 1024;
static PYTHON_MISSING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^ModuleNotFoundError: No module named ['\x22]([A-Za-z_][A-Za-z_0-9.]*)['\x22]\r?$",
    )
    .expect("valid Python error pattern")
});
static NODE_MISSING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^Error(?: \[ERR_MODULE_NOT_FOUND\])?: Cannot find (?:module|package) ['\x22]([^'\x22\r\n]+)['\x22]")
        .expect("valid Node error pattern")
});
static DISTRIBUTION_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[a-z0-9][a-z0-9._-]*").expect("valid distribution name pattern")
});
static NPM_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]*$")
        .expect("valid npm name pattern")
});

struct Offer {
    reason: String,
    executable: PathBuf,
    args: Vec<OsString>,
    directory: PathBuf,
    create_venv_with: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Versta: {error}");
            ExitCode::FAILURE
        }
    }
}

fn find(program: &OsStr) -> Option<PathBuf> {
    environment::resolve(
        program,
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("PATHEXT").as_deref(),
    )
}

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(OsStr::to_str) {
        Some("path") => {
            if let Some(program) = args.next() {
                match find(&program) {
                    Some(found) => println!("{}", found.display()),
                    None => {
                        eprintln!("{} is unavailable on PATH.", program.to_string_lossy());
                        return Ok(ExitCode::FAILURE);
                    }
                }
            } else if let Some(path) = std::env::var_os("PATH") {
                for (index, directory) in std::env::split_paths(&path).enumerate() {
                    let suffix = if directory.is_dir() {
                        ""
                    } else {
                        " (unavailable)"
                    };
                    println!("{:>2}. {}{suffix}", index + 1, directory.display());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("run") => {
            let program = args
                .next()
                .ok_or("Usage: versta run <program> [arguments]")?;
            let executable = find(&program).ok_or_else(|| {
                format!(
                    "{} was not found. Try versta path.",
                    program.to_string_lossy()
                )
            })?;
            let directory = std::env::current_dir()?;
            let args: Vec<_> = args.collect();
            execute(&executable, &args, &directory)
        }
        Some("shell-init") => {
            if let Some(shell) = args.next().as_deref().and_then(OsStr::to_str) {
                install_shell_hooks(shell)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            println!(
                "versta path [command]          Inspect the current shell's executable search path"
            );
            println!("versta run <program> [args]   Run a command with dependency assistance");
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn install_shell_hooks(shell: &str) -> io::Result<()> {
    let programs = ["python", "python3", "node", "go", "cargo"];
    match shell {
        "zsh" => {
            for program in programs {
                println!(
                    r#"if ! alias {program} >/dev/null 2>&1 && ! typeset -f {program} >/dev/null 2>&1; then
    function {program} {{
        if [ "$#" -eq 0 ] || [ ! -t 0 ] || [ ! -t 2 ]; then
            command {program} "$@"
        else
            command "$VERSTA_TERMINAL_HELPER" run {program} "$@"
        fi
    }}
fi"#
                );
            }
        }
        "fish" => {
            for program in programs {
                println!(
                    r#"if not functions -q {program}
    function {program}
        if test (count $argv) -gt 0; and isatty 0; and isatty 2
            command "$VERSTA_TERMINAL_HELPER" run {program} $argv
        else
            command {program} $argv
        end
    end
end"#
                );
            }
        }
        #[cfg(windows)]
        "cmd" => register_cmd_aliases(programs.into_iter().chain(["py"]))?,
        _ => {}
    }
    Ok(())
}

#[cfg(windows)]
fn register_cmd_aliases(programs: impl IntoIterator<Item = &'static str>) -> io::Result<()> {
    use windows_sys::Win32::System::Console::{AddConsoleAliasW, GetConsoleAliasW};

    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let shell = wide("cmd.exe");
    let mut existing = vec![0u16; 8192];
    for program in programs {
        let name = wide(program);
        let target = wide(&format!("versta run {program} $*"));
        // These aliases belong to the current pseudoconsole and leave the
        // user's existing DOSKEY aliases and command processor settings alone.
        unsafe {
            if GetConsoleAliasW(
                name.as_ptr(),
                existing.as_mut_ptr(),
                (existing.len() * 2) as u32,
                shell.as_ptr(),
            ) != 0
            {
                continue;
            }
            if AddConsoleAliasW(name.as_ptr(), target.as_ptr(), shell.as_ptr()) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

fn execute(
    executable: &Path,
    args: &[OsString],
    directory: &Path,
) -> Result<ExitCode, Box<dyn std::error::Error>> {
    if args.is_empty() || !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        let status = Command::new(executable)
            .args(args)
            .current_dir(directory)
            .status()?;
        return Ok(exit_code(status));
    }
    let mut child = Command::new(executable)
        .args(args)
        .current_dir(directory)
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut capture = VecDeque::with_capacity(CAPTURE_LIMIT);
    let mut chunk = [0; 4096];
    let captured = (|| -> io::Result<_> {
        loop {
            let len = stderr.read(&mut chunk)?;
            if len == 0 {
                break;
            }
            io::stderr().write_all(&chunk[..len])?;
            let overflow = (capture.len() + len).saturating_sub(CAPTURE_LIMIT);
            capture.drain(..overflow);
            capture.extend(&chunk[..len]);
        }
        Ok(capture)
    })();
    drop(stderr);
    let status = child.wait()?;
    let capture = captured?;
    let code = exit_code(status);
    if status.success() {
        return Ok(code);
    }

    if let Some(offer) = dependency_offer(
        executable,
        args,
        directory,
        &String::from_utf8_lossy(&capture.into_iter().collect::<Vec<_>>()),
    ) {
        ask(offer)?;
    }
    Ok(code)
}

fn exit_code(status: std::process::ExitStatus) -> ExitCode {
    ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    )
}

fn dependency_offer(
    executable: &Path,
    args: &[OsString],
    directory: &Path,
    output: &str,
) -> Option<Offer> {
    let program = executable.file_stem()?.to_str()?.to_ascii_lowercase();
    if program.starts_with("python") || program == "py" {
        let import = PYTHON_MISSING.captures(output)?.get(1)?.as_str();
        let Some(distribution) = python_distribution(import) else {
            eprintln!("\nVersta: no verified package mapping for {import}. Check your project's dependency file.");
            return None;
        };
        let selector: Vec<_> = args
            .iter()
            .take_while(|arg| {
                program == "py"
                    && arg.to_str().is_some_and(|arg| {
                        arg.strip_prefix('-').is_some_and(|version| {
                            version.starts_with('3')
                                && version
                                    .bytes()
                                    .all(|digit| digit.is_ascii_digit() || digit == b'.')
                        })
                    })
            })
            .cloned()
            .collect();
        let target = Command::new(executable)
            .args(selector)
            .args(["-I", "-c", "import json,sys; print(json.dumps([sys.executable,sys.prefix != sys.base_prefix]))"])
            .current_dir(directory)
            .output().ok()?;
        let (interpreter, is_venv): (PathBuf, bool) =
            serde_json::from_slice(&target.stdout).ok()?;
        if !target.status.success() || !interpreter.is_absolute() {
            return None;
        }
        let locked = [
            "requirements.lock",
            "uv.lock",
            "poetry.lock",
            "Pipfile",
            "Pipfile.lock",
        ]
        .iter()
        .any(|name| directory.join(name).is_file());
        if locked {
            eprintln!("\nVersta: this project declares Python dependencies. Use its dependency manager to install them.");
            return None;
        }
        let requirements = directory.join("requirements.txt");
        let package_args = if requirements.is_file() {
            let contents = std::fs::read_to_string(&requirements).ok()?;
            let normalize = |name: &str| name.to_ascii_lowercase().replace(['_', '.'], "-");
            let declared = contents.lines().any(|line| {
                DISTRIBUTION_NAME
                    .find(line.trim_start())
                    .is_some_and(|name| normalize(name.as_str()) == normalize(distribution))
            });
            if !declared {
                eprintln!("\nVersta: {distribution} is missing from requirements.txt.");
                return None;
            }
            vec!["-r", "requirements.txt"]
        } else if directory.join("pyproject.toml").is_file() {
            eprintln!("\nVersta: check the dependency declarations in this Python project.");
            return None;
        } else {
            vec![distribution]
        };
        let mut pip_args = vec!["-m", "pip", "--require-virtualenv", "install"];
        pip_args.extend(package_args);
        let description = if requirements.is_file() {
            "install the dependencies declared in requirements.txt".to_owned()
        } else {
            format!("install the latest compatible {distribution}")
        };
        if is_venv {
            return Some(offer(directory, interpreter, &pip_args,
                format!("Python could not import {import}. Use this virtual environment to {description}?")));
        }
        let project_file = args.first().is_some_and(|arg| {
            let script = Path::new(arg);
            script.extension() == Some(OsStr::new("py"))
                && directory
                    .join(script)
                    .canonicalize()
                    .ok()
                    .zip(directory.canonicalize().ok())
                    .is_some_and(|(path, project)| path.starts_with(project))
        });
        if !project_file && !requirements.is_file() {
            eprintln!("\nVersta: activate a Python virtual environment to install {distribution}.");
            return None;
        }
        let virtualenv = directory.join(".venv");
        if std::fs::symlink_metadata(&virtualenv).is_ok() {
            eprintln!("\nVersta: this project already has a .venv. Activate it and run the command again.");
            return None;
        }
        let python = if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        };
        let mut proposal = offer(
            directory,
            virtualenv.join(python),
            &pip_args,
            format!("Python could not import {import}. Create a local .venv and {description}?"),
        );
        proposal.create_venv_with = Some(interpreter);
        return Some(proposal);
    }

    if program == "node" {
        let package = NODE_MISSING.captures(output)?.get(1)?.as_str();
        return node_offer(directory, package);
    }
    if program == "go"
        && output.contains("missing go.sum entry")
        && directory.join("go.mod").is_file()
    {
        return Some(offer(
            directory,
            executable.to_owned(),
            &["mod", "download"],
            "Download the Go modules declared in go.mod? This may update go.sum.".into(),
        ));
    }
    if program == "cargo"
        && output.contains("no matching package named")
        && output.contains("offline mode")
        && directory.join("Cargo.lock").is_file()
    {
        return Some(offer(
            directory,
            executable.to_owned(),
            &["fetch", "--locked"],
            "Download the Rust dependencies pinned in Cargo.lock?".into(),
        ));
    }
    None
}

fn python_distribution(import: &str) -> Option<&'static str> {
    match import {
        "PIL" => Some("Pillow"),
        "yaml" => Some("PyYAML"),
        "dotenv" => Some("python-dotenv"),
        "sklearn" => Some("scikit-learn"),
        "cv2" => Some("opencv-python"),
        "bs4" => Some("beautifulsoup4"),
        "requests" => Some("requests"),
        "numpy" => Some("numpy"),
        "pandas" => Some("pandas"),
        "flask" => Some("Flask"),
        "fastapi" => Some("fastapi"),
        "pytest" => Some("pytest"),
        _ => None,
    }
}

fn node_offer(directory: &Path, package: &str) -> Option<Offer> {
    if !NPM_NAME.is_match(package) {
        return None;
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("package.json")).ok()?).ok()?;
    let declared = ["dependencies", "devDependencies", "optionalDependencies"]
        .iter()
        .any(|field| manifest[field].get(package).is_some());
    if !declared {
        eprintln!("\nVersta: {package} is missing, but it is not declared in this project's package.json.");
        return None;
    }
    if manifest["workspaces"].is_array()
        || manifest["packageManager"]
            .as_str()
            .is_some_and(|manager| !manager.starts_with("npm@"))
        || ["pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb"]
            .iter()
            .any(|name| directory.join(name).is_file())
    {
        eprintln!("\nVersta: use the package manager configured by this project.");
        return None;
    }
    let npm = find(OsStr::new("npm"))?;
    Some(offer(directory, npm, &["install", "--ignore-scripts"],
        format!("Restore {package} and other dependencies declared in package.json? npm may update the lockfile.")))
}

fn offer(directory: &Path, executable: PathBuf, args: &[&str], reason: String) -> Offer {
    Offer {
        reason,
        executable,
        args: args.iter().map(OsString::from).collect(),
        directory: directory.to_owned(),
        create_venv_with: None,
    }
}

fn ask(offer: Offer) -> io::Result<()> {
    eprintln!("\nVersta: {}", offer.reason);
    if let Some(python) = &offer.create_venv_with {
        eprintln!("  {python:?} -m venv .venv");
    }
    eprintln!(
        "  {:?} {}",
        offer.executable,
        offer
            .args
            .iter()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    eprintln!("  Folder: {:?}", offer.directory);
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Ok(());
    }
    eprint!("Install? [Y/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if !answer.trim().eq_ignore_ascii_case("y") {
        eprintln!("Skipped.");
        return Ok(());
    }
    if let Some(python) = &offer.create_venv_with {
        std::fs::create_dir(offer.directory.join(".venv"))?;
        let setup = Command::new(python)
            .args(["-m", "venv", ".venv"])
            .current_dir(&offer.directory)
            .status()?;
        if !setup.success() {
            eprintln!("Python could not finish creating .venv ({setup}).");
            return Ok(());
        }
    }
    let status = Command::new(&offer.executable)
        .args(offer.args)
        .current_dir(offer.directory)
        .status()?;
    if status.success() && offer.create_venv_with.is_some() {
        eprintln!(
            "Dependencies are ready. Activate .venv or run your script with {:?}.",
            offer.executable
        );
    } else if status.success() {
        eprintln!("Dependencies are ready. Run your original command again.");
    } else {
        eprintln!("The package manager exited with {status}.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_not_inferred_from_arbitrary_imports() {
        assert_eq!(python_distribution("PIL"), Some("Pillow"));
        assert_eq!(python_distribution("dotenv"), Some("python-dotenv"));
        assert_eq!(python_distribution("internal_auth"), None);
        assert!(!NPM_NAME.is_match("./local-module"));
        assert!(!NPM_NAME.is_match("pkg/subpath"));
        assert!(!NPM_NAME.is_match("@scope/pkg@latest"));
        assert!(NPM_NAME.is_match("@scope/pkg"));
    }

    #[test]
    fn rust_and_go_recovery_requires_a_project_manifest() {
        let directory = std::env::temp_dir().join(format!(
            "versta-terminal-rules-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let rust_error = "error: no matching package named `fixture` found\nusing offline mode";
        let go_error = "missing go.sum entry for module providing package example.test/fixture";
        assert!(dependency_offer(Path::new("cargo"), &[], &directory, rust_error).is_none());
        assert!(dependency_offer(Path::new("go"), &[], &directory, go_error).is_none());
        std::fs::write(directory.join("Cargo.lock"), "version = 4").unwrap();
        std::fs::write(directory.join("go.mod"), "module example.test/fixture").unwrap();
        let rust = dependency_offer(Path::new("cargo"), &[], &directory, rust_error).unwrap();
        let go = dependency_offer(Path::new("go"), &[], &directory, go_error).unwrap();
        assert_eq!(rust.args, ["fetch", "--locked"]);
        assert_eq!(go.args, ["mod", "download"]);
        std::fs::remove_file(directory.join("Cargo.lock")).unwrap();
        std::fs::remove_file(directory.join("go.mod")).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
