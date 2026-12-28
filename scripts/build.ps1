param([switch]$PackageOnly)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (!$PackageOnly) {
        npm.cmd ci
        if ($LASTEXITCODE) { throw 'npm ci failed' }
        npm.cmd test
        if ($LASTEXITCODE) { throw 'Frontend tests failed' }
        npm.cmd run build
        if ($LASTEXITCODE) { throw 'Frontend build failed' }
        cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol
        if ($LASTEXITCODE) { throw 'Native tests failed' }
        cargo build --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol
        if ($LASTEXITCODE) { throw 'Native build failed' }
    }

    $version = (Get-Content package.json -Raw | ConvertFrom-Json).version
    $name = "CarbonClock-$version-win-x64"
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'src-tauri/target' }
    $build = Join-Path $target 'release'
    $exe = Join-Path $build 'carbonclock.exe'
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $exe).Path)
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664) { throw 'Expected x64 executable' }
    $paths = @('LICENSE','README.md','NOTICE.md','QA.md','THIRD_PARTY.md')
    $out = "out/$name"
    New-Item -Type Directory -Path "$out/docs/WebView2" -Force | Out-Null
    Copy-Item -LiteralPath $exe -Destination "$out/CarbonClock.exe"
    Copy-Item -LiteralPath $paths -Destination $out
    Copy-Item -Path docs/WebView2/*.txt -Destination "$out/docs/WebView2"
    Copy-Item -Path docs/*.png -Destination "$out/docs"
    Copy-Item docs/carbon-clock.svg -Destination "$out/docs"
    $paths += @('docs/WebView2/*.txt', 'docs/*.png', 'docs/carbon-clock.svg', 'CarbonClock.exe')
    if ([Text.Encoding]::ASCII.GetString($bytes) -match 'WebView2Loader\.dll') {
        Copy-Item -LiteralPath (Join-Path $build 'WebView2Loader.dll') -Destination $out
        $paths += 'WebView2Loader.dll'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $dest = (Resolve-Path out).Path
    $bundle = Join-Path $dest "$name.zip"
    $tmp = Join-Path $dest "$name-$([Guid]::NewGuid()).tmp"
    $zip = [IO.Compression.ZipFile]::Open($tmp, 'Create')
    try {
        $root = (Resolve-Path $out).Path
        foreach ($item in $paths) {
            foreach ($file in Get-ChildItem -Path (Join-Path $out $item) -File) {
                $entry = $file.FullName.Substring($root.Length + 1).Replace('\','/')
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$file.FullName,"$name/$entry")
            }
        }
    } finally { $zip.Dispose() }
    Move-Item -LiteralPath $tmp -Destination $bundle -Force
    Get-FileHash $bundle
} finally { Pop-Location }
