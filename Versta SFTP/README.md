# Versta SFTP

Browse local and remote files side by side over SSH. Open saved hosts in tabs, drag files to start transfers, and preview images, videos, and archives. Supported text files can be edited in the workspace.

## Run locally

From this directory, install Node.js 22, stable Rust, and the platform dependencies listed in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm ci
npm run app:dev
```

Run `npm test` for the frontend and Rust tests. Run `npm run build` to build the frontend into `dist-ui/`.

For the Windows suite installer, use [Versta Tools Releases](https://github.com/Heperxxmax/Versta-Tools/releases) or build it from the repository root with `npm run dist`. Versta App handles updates for SFTP when installed as part of the suite.

[MIT license](LICENSE)
