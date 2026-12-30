param([string]$Target = 'src-tauri/target')
$ErrorActionPreference = 'Stop'
$runtime = "$env:WINDIR/Microsoft.NET/Framework64/v4.0.30319"
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$payload = Join-Path $Target "release/bundle/nsis/Versta App_${version}_x64-setup.exe"
$output = New-Item -ItemType Directory -Force out/installer
$resources = Join-Path $Target 'Versta-Setup.g.resources'
$writer = New-Object System.Resources.ResourceWriter($resources)
try {
    foreach ($name in 'Onest', 'Onest-Action', 'Onest-Latin', 'Onest-Latin-Action') {
        $file = Resolve-Path "Versta Terminal/src-tauri/fonts/$name.ttf"
        $writer.AddResource("fonts/$($name.ToLowerInvariant()).ttf", [IO.File]::OpenRead($file), $true)
    }
} finally {
    $writer.Close()
}
& "$runtime/csc.exe" /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 `
    "/reference:$runtime/WPF/PresentationFramework.dll" "/reference:$runtime/WPF/PresentationCore.dll" `
    "/reference:$runtime/WPF/WindowsBase.dll" /reference:System.Xaml.dll `
    /win32icon:src-tauri/icons/icon.ico "/resource:$payload,package.exe" "/resource:$resources,Versta-Setup.g.resources" `
    /resource:installer/Window.xaml,Window.xaml /resource:ui/Onest-OFL.txt,Onest-OFL.txt `
    "/out:$output/Versta-Setup.exe" "$PSScriptRoot\Setup.cs" "$PSScriptRoot\FolderPicker.cs"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
