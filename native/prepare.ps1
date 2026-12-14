# Acquire pinned C++ headers, native Windows DLLs and Silero data. No interpreter required.
$ErrorActionPreference = 'Stop'
$dest = Join-Path $PSScriptRoot '../target/native'
$runtime = Join-Path $dest 'runtime'
New-Item -ItemType Directory -Force $runtime | Out-Null
foreach ($spec in (Get-Content -Raw "$PSScriptRoot/dependencies.json" | ConvertFrom-Json)) {
    $path = Join-Path $dest "$($spec.sha).zip"
    if (!(Test-Path $path)) {
        curl.exe --fail --location --silent --show-error --retry 3 $spec.url -o "$path.part"
        if ($LASTEXITCODE) { throw "Download failed for $($spec.url)" }
        Move-Item -LiteralPath "$path.part" -Destination $path -Force
    }
    if ((Get-FileHash $path).Hash -ne $spec.sha) { throw "Bad checksum for $path" }
    $zip = [IO.Compression.ZipFile]::OpenRead($path)
    try {
        foreach ($entry in $zip.Entries) {
            if (!$entry.Name) { continue }
            $name = $entry.FullName
            if ($name -match '^CTranslate2-4\.9\.3/include/([\w./-]+)$' -and !$name.Contains('..')) {
                $out = Join-Path $dest "include/$($Matches[1])"
            } elseif ($name -match '^(ctranslate2/ctranslate2\.dll|runtimes/win-x64/native/libiomp5md\.dll|onnxruntime/capi/onnxruntime(_providers_shared)?\.dll|faster_whisper/assets/silero_vad_v6\.onnx)$') {
                $out = Join-Path $runtime $entry.Name
            } elseif ($spec.url.EndsWith('.nupkg') -and $name -in 'license.txt','share/doc/compiler/licensing/openmp/third-party-programs.txt') {
                $out = Join-Path $runtime "Intel-$($entry.Name)"
            } elseif ($name -eq 'CTranslate2-4.9.3/LICENSE') {
                $out = Join-Path $runtime 'CTranslate2-LICENSE.txt'
            } elseif ($name -match '^onnxruntime/(LICENSE|ThirdPartyNotices.txt)$') {
                $out = Join-Path $runtime "onnxruntime-$([IO.Path]::GetFileNameWithoutExtension($Matches[1])).txt"
            } elseif ($name -match '^([\w.-]+)\.dist-info/(licenses/)?(LICENSE.*|ThirdPartyNotices.*)$') {
                $out = Join-Path $runtime "$($Matches[1])-$($Matches[3]).txt"
            } else { continue }
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($out)) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $out, $true)
        }
    } finally { $zip.Dispose() }
}
