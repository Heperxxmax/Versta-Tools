# Releasing Versta Tools

The **Windows x64** workflow checks the suite on pushes to `main`. Run it manually to stage a draft with the installer, the portable ZIP, and SHA-256 checksums. Publish the draft after reviewing the build.

## Signed Windows updates

Set these Actions variables in the repository:

- `VERSTA_UPDATE_REPOSITORY` — public GitHub repository in `owner/repo` form. Use `Heperxxmax/Versta-Tools` to host the downloads here.
- `VERSTA_UPDATE_PUBLIC_KEY` — contents of the Tauri signing `.pub` file.

Set `TAURI_SIGNING_PRIVATE_KEY` as an Actions secret and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the private key is password-protected. If a separate repository hosts releases, configure `VERSTA_RELEASE_TOKEN` with contents write access there. Keep the private key out of the repository.

Increase the suite version in `package.json` and `src-tauri/Cargo.toml`, refresh `src-tauri/Cargo.lock`, and run the Windows workflow. It signs the NSIS update payload and adds `latest.json` to the draft. Mark the published release as latest so installed clients can find it. The first installer built with the endpoint and public key enrolls the machine in that update channel.
