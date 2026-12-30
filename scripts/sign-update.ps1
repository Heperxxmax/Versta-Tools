param(
    [Parameter(Mandatory)][string]$Repository,
    [string]$Target = 'src-tauri/target',
    [string]$Output = '.'
)

$ErrorActionPreference = 'Stop'
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$bundle = Join-Path $Target "release/bundle/nsis/Versta App_${version}_x64-setup.exe"
$artifact = Join-Path $Output 'VerstaApp-update-x64.exe'
Copy-Item -LiteralPath $bundle -Destination $artifact -Force

node "Versta SFTP/node_modules/@tauri-apps/cli/tauri.js" signer sign --app-version $version $artifact | Out-Null
if ($LASTEXITCODE) { throw 'Update signing failed.' }

$manifest = @{
    version = $version
    platforms = @{
        'windows-x86_64' = @{
            url = "https://github.com/$Repository/releases/download/v$version/VerstaApp-update-x64.exe"
            signature = (Get-Content -LiteralPath "$artifact.sig" -Raw).Trim()
        }
    }
} | ConvertTo-Json -Depth 4
[IO.File]::WriteAllText((Join-Path (Resolve-Path $Output) 'latest.json'), $manifest)
