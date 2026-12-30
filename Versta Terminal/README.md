# Versta Terminal

Desktop terminal with local shells and SSH for Windows x64 and macOS Apple Silicon. Each tab runs a native shell inside a pseudoterminal.

## Run locally

Install stable Rust 1.95 or newer and the native build tools for your platform. Versta Terminal uses a native Rust window and can start directly from its executable.

```sh
cargo build --manifest-path src-tauri/Cargo.toml --bins
cargo run --manifest-path src-tauri/Cargo.toml --bin versta-terminal
```

Build both executables for release with `cargo build --manifest-path src-tauri/Cargo.toml --release --bins`. The output is in `src-tauri/target/release/`. Keep the two executables together. To open a specific directory, use the profile picker or pass the directory as the desktop executable's first argument.

## SSH hosts

Use SSH next to Find to search saved hosts or enter a new address. Save stores the host metadata and optional key path in local preferences. Connect opens the system OpenSSH client in its own tab. Install the OpenSSH Client optional feature on Windows if needed. Passwords and passphrases are entered directly in the terminal.

The terminal uses the same layouts, bundled fonts, animations and time-based panorama on both platforms. Window controls, local shells, keyboard modifiers and transparency effects follow the operating system.

## Shells and PATH

- Windows tabs use the current user and system environment by default. Choose **Use environment from the process that launched Versta** in the profile picker when starting from an IDE or an activated environment.
- macOS opens the configured shell as an interactive login shell. Its usual startup files manage Homebrew and other shell tools.
- Run `versta path` or `versta path python` inside a local tab to inspect the effective PATH and find an external executable. Each shell applies its own aliases and functions.

## Terminal shortcuts

Open Settings from the sliders in the title bar to choose the default shell for startup and new tabs or edit any shortcut. Click a shortcut, press the new combination, or press Esc to cancel.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| Settings | Ctrl+, | Command+, |
| New tab | Ctrl+Shift+T | Command+T |
| New terminal options | Ctrl+Shift+N | Command+N |
| Close tab | Ctrl+Shift+W | Command+W |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Find in terminal | Ctrl+F (or Ctrl+Shift+F) | Command+F |
| Copy selection | Ctrl+Shift+C | Command+C |
| Paste | Ctrl+Shift+V | Command+V |
| Select all output | Ctrl+Shift+A | Command+A |
| Interrupt the current command | Ctrl+C | Ctrl+C |

## Dependency assistance

PowerShell, Command Prompt, Zsh, Bash, and Fish tabs enable dependency assistance automatically for interactive Python, Node.js, Go, and Cargo commands. For example:

```sh
python app.py
node app.js
```

Existing aliases and functions take precedence. Integration is local to the session and leaves your shell startup files alone.

The helper only makes an offer after a recognized command failure. It prints the exact command and working directory. Enter **Y** to install or **N** to skip. The original process exit status is kept and the original command is never rerun automatically.

| Runtime | Supported recovery |
| --- | --- |
| Python | Install a recognized distribution in the active virtual environment, or create a project-local `.venv` with confirmation. pip selects the latest compatible release when the project has no dependency declarations. A matching `requirements.txt` takes precedence. |
| Node.js | Restore a missing package declared by the current npm project. Package lifecycle scripts stay disabled during this operation. |
| Go | Download modules already declared in `go.mod` when a missing checksum blocks the command. |
| Rust | Fetch dependencies pinned in `Cargo.lock` when Cargo reports an offline cache miss. |

Unknown Python imports and undeclared npm packages require manual review. PowerShell profiles, PATH diagnostics, and assistance run on the local host. WSL tabs use the selected distribution's own environment.
