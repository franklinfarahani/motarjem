param([switch]$WorkerOnly)
$ErrorActionPreference = 'Stop'
$tool = 'cargo-about-0.9.3-x86_64-pc-windows-msvc'
$archive = "target/$tool.tar.gz"
if (!(Test-Path -LiteralPath $archive)) {
    curl.exe -fsSL --retry 3 "https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/$tool.tar.gz" -o "$archive.part"
    if ($LASTEXITCODE) { throw 'Could not download cargo-about' }
    Move-Item -LiteralPath "$archive.part" -Destination $archive -Force
}
if ((Get-FileHash $archive).Hash -ne '9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02') {
    throw 'Bad checksum for cargo-about'
}
tar -xf $archive -C target "$tool/cargo-about.exe"
if ($LASTEXITCODE) { throw 'Could not unpack cargo-about' }

function Write-RustNotices($Manifest, $OutputFile) {
    $report = "$OutputFile.json"
    & "./target/$tool/cargo-about.exe" generate --workspace --locked --fail --manifest-path $Manifest --config about.toml --format json -o $report
    if ($LASTEXITCODE) { throw "License scan failed for $Manifest" }
    $data = Get-Content -Raw -LiteralPath $report | ConvertFrom-Json -AsHashtable
    if (!$data.licenses.Count) { throw "Empty license report for $Manifest" }
    $extra = Get-Content -Raw -LiteralPath .github/rust-attributions.txt
    $needsExtra = $false
    $sections = foreach ($license in $data.licenses) {
        $crates = $license.used_by.crate | Sort-Object name,version
        $names = $crates | ForEach-Object { "$($_.name) $($_.version)" }
        "$($license.id) - $($names -join ', ')"
        if ($license.source_path -or $license.id -notin 'MIT','BSD-3-Clause') {
            $license.text
            continue
        }
        foreach ($crate in $crates) {
            $root = Split-Path $crate.manifest_path
            $files = Get-ChildItem -LiteralPath $root -File | Where-Object Name -Match '^(LICENSE|AUTHORS|THIRD_PARTY_NOTICES)(\..*)?$'
            if ($files.Name -match '^LICENSE') {
                "$($crate.name) $($crate.version)"
                Get-Content -Raw -LiteralPath $files.FullName
            } elseif ($license.id -eq 'MIT' -and $extra -match "(?m)(^|, )$([regex]::Escape($crate.name))(?=,|:|\r?$)") {
                $needsExtra = $true
            } else {
                throw "Missing attribution for $($crate.name) $($crate.version)"
            }
        }
    }
    if ($needsExtra) { $sections += $extra }
    $sections | Set-Content -LiteralPath $OutputFile -Encoding utf8
}

Write-RustNotices native/Cargo.toml target/native/runtime/Rust-NOTICES.txt
if (!$WorkerOnly) {
    Write-RustNotices Cargo.toml target/Rust-NOTICES.txt
}
