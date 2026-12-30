<p align="center">
  <img src="src-tauri/icons/icon.png" width="88" height="88" alt="Versta Tools logo">
</p>

<h1 align="center">Versta Tools</h1>

<p align="center">A terminal and an SFTP client in one desktop toolkit.</p>

<p align="center">
  <a href="https://github.com/Heperxxmax/Versta-Tools/releases">Releases</a> ·
  <a href="Versta%20Terminal/README.md">Terminal</a> ·
  <a href="Versta%20SFTP/README.md">SFTP</a>
</p>

## The tools

| Tool | What it does |
| --- | --- |
| [**Versta Terminal**](Versta%20Terminal) | Open local shells and SSH sessions in tabs. Save hosts, search terminal output, and configure keyboard shortcuts. |
| [**Versta SFTP**](Versta%20SFTP) | Browse local and remote files side by side, queue transfers, and preview or edit files before sending them back. |

**Versta App** is the launcher for both tools. Pick one to open it. When you close the tool, the launcher returns.

## 📦 Install on Windows

Download the x64 installer from [GitHub Releases](https://github.com/Heperxxmax/Versta-Tools/releases). It includes both tools. For a portable copy, extract all four executables from the ZIP into the same folder and run `versta-app.exe`.

Windows builds require WebView2. Enable the Windows OpenSSH Client optional feature if you use Terminal's SSH connections.

## Build from source

Use Node.js 22, stable Rust, and the platform build tools. On Windows, install the Visual Studio C++ Build Tools, the Windows SDK, and WebView2. On macOS, install the Xcode Command Line Tools.

```sh
npm run setup
npm start
```

| Command | Output |
| --- | --- |
| `npm run build` | Portable executables in `out/` |
| `npm run dist` | Windows installer in `out/installer/`, or a macOS application bundle |

Source for the launcher lives in [`ui/`](ui) and [`src-tauri/`](src-tauri). The Windows installer is in [`installer/`](installer).

## Releases and updates

The Windows workflow builds and tests the suite and can stage a draft release. When the signed update channel is configured, installed Windows builds check at startup and once an hour while the launcher is running. An update covers both tools and waits for active tools to close before installing.

See [the release guide](RELEASING.md) for signing and publishing.

## License

[Versta SFTP](Versta%20SFTP/LICENSE) is available under the MIT license. The bundled [Onest](ui/Onest-OFL.txt) and [Syne](Versta%20Terminal/src-tauri/fonts/Syne-OFL.txt) fonts have their own licenses.
