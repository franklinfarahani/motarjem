# Build the lean Windows application and its separately downloadable caption engine.
[CmdletBinding()]
param([switch]$WorkerOnly, [string]$DesktopTarget = 'target')
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & ./native/prepare.ps1
    & ./.github/notices.ps1 -WorkerOnly:$WorkerOnly
    $workerTarget = if ($env:CARGO_TARGET_DIR) {
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($env:CARGO_TARGET_DIR)
    } else {
        Join-Path $PWD 'native/target'
    }
    cargo build --release --locked --manifest-path native/Cargo.toml --target-dir $workerTarget
    if ($LASTEXITCODE) { throw 'Native caption engine build failed' }
    $runtime = Join-Path $PWD 'target/native/runtime'
    Copy-Item -LiteralPath LICENSE,native/Silero-LICENSE.txt -Destination $runtime -Force
    Copy-Item -LiteralPath (Join-Path $workerTarget 'release/motarjem-worker.exe') -Destination $runtime -Force

    # Use the toolchain's redistributable files, never copies from System32.
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($LASTEXITCODE -or !$vs) { throw 'Install the Visual Studio x64 C++ tools' }
    $version = (Get-Content -Raw -LiteralPath (Join-Path $vs 'VC/Auxiliary/Build/Microsoft.VCRedistVersion.default.txt')).Trim()
    $crt = @(Get-ChildItem -LiteralPath (Join-Path $vs "VC/Redist/MSVC/$version/x64") -Directory -Filter 'Microsoft.VC*.CRT')
    if ($crt.Count -ne 1) { throw 'Expected one x64 Visual C++ runtime directory' }
    $crtFiles = @('msvcp140.dll','msvcp140_1.dll','vcruntime140.dll','vcruntime140_1.dll')
    foreach ($name in $crtFiles) {
        Copy-Item -LiteralPath (Join-Path $crt[0].FullName $name) -Destination (Join-Path $runtime $name) -Force
    }
    & "$runtime/motarjem-worker.exe" check
    if ($LASTEXITCODE) { throw 'Caption engine self-test failed' }

    # Never include a model folder or an entire dependency archive in the release.
    $files = @('motarjem-worker.exe','ctranslate2.dll','libiomp5md.dll','onnxruntime.dll',
        'onnxruntime_providers_shared.dll','silero_vad_v6.onnx','CTranslate2-LICENSE.txt',
        'onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt','faster_whisper-1.2.1-LICENSE.txt',
        'Intel-license.txt','Intel-third-party-programs.txt','Silero-LICENSE.txt','LICENSE','Rust-NOTICES.txt') + $crtFiles
    $temp = Join-Path $PWD "target/native/$([guid]::NewGuid()).tmp"
    $archive = [IO.Compression.ZipFile]::Open($temp, 'Create')
    try {
        foreach ($name in $files) {
            $entry = $archive.CreateEntry($name)
            $entry.LastWriteTime = [DateTimeOffset]'2000-01-01T00:00:00Z'
            $stream = $entry.Open()
            try {
                $file = [IO.File]::OpenRead("$runtime/$name")
                try { $file.CopyTo($stream) } finally { $file.Dispose() }
            } finally { $stream.Dispose() }
        }
    } finally { $archive.Dispose() }
    Move-Item -LiteralPath $temp -Destination target/native/caption.zip -Force
    if ($WorkerOnly) { return }

    cargo build --release --locked --bin motarjem --target-dir $DesktopTarget
    if ($LASTEXITCODE) { throw 'Desktop build failed' }
    $dest = Join-Path $PWD 'dist/Motarjem'
    if ((Test-Path "$dest/models") -or (Test-Path "$dest/tools")) {
        throw 'Move the previous full bundle out of dist/Motarjem before packaging.'
    }
    New-Item -ItemType Directory -Force $dest | Out-Null
    try {
        Copy-Item "$DesktopTarget/release/motarjem.exe" "$dest/Motarjem.exe" -Force
    } catch [IO.IOException] {
        if (($_.Exception.HResult -band 0xffff) -ne 32) { throw }
        $dest = New-Item -ItemType Directory -Path "dist/Motarjem-$([guid]::NewGuid())"
        Copy-Item "$DesktopTarget/release/motarjem.exe" "$dest/Motarjem.exe"
    }
    Copy-Item LICENSE,target/Rust-NOTICES.txt,assets/OFL.txt,assets/Inter-OFL.txt,assets/Lucide-LICENSE.txt,README.md,"$runtime/vcruntime140.dll" -Destination $dest -Force
    $licenses = & "$dest/Motarjem.exe" --licenses | Out-String
    if ($LASTEXITCODE) { throw 'Could not read the standalone executable licenses' }
    foreach ($notice in 'Commons Clause','gpui [0-9]','SIL OPEN FONT LICENSE','Lucide Icons','Cole Bemis') {
        if ($licenses -notmatch $notice) { throw "Missing notice in standalone executable: $notice" }
    }
    $readmeAssets = New-Item -ItemType Directory -Path (Join-Path $dest 'assets') -Force
    Copy-Item -LiteralPath assets/motarjem.svg,assets/editor.png,assets/editor-light.png,assets/editor-fa.png,assets/editor-fa-dark.png -Destination $readmeAssets.FullName -Force
    Copy-Item target/native/caption.zip dist/caption.zip -Force
    Write-Output "$dest/Motarjem.exe"
} finally { Pop-Location }
