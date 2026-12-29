param([switch]$PackageOnly)
$ErrorActionPreference = 'Stop'
# PackageOnly must never silently ship old WebView assets from an earlier build.
function Assert-FrontendProvenance([string]$Root, [IO.FileInfo]$Exe, [string]$Embedded) {
    $index = Get-Item -LiteralPath (Join-Path $Root 'dist/index.html')
    $inputs = @(Get-ChildItem -LiteralPath (Join-Path $Root 'src') -Recurse -File)
    foreach ($name in @('index.html','package.json','package-lock.json','tsconfig.json','vite.config.ts')) {
        $inputs += Get-Item -LiteralPath (Join-Path $Root $name)
    }
    if (@($inputs | Where-Object LastWriteTimeUtc -gt $index.LastWriteTimeUtc).Count) {
        throw 'Frontend sources are newer than dist/index.html; rerun npm run build'
    }
    $html = Get-Content -LiteralPath $index.FullName -Raw -Encoding UTF8
    $names = @([regex]::Matches($html, '(?:src|href)\s*=\s*["'']/assets/([A-Za-z0-9._-]+\.(?:js|css))["'']') |
        ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    if (!@($names | Where-Object { $_ -like '*.js' }).Count) {
        throw 'Expected a fresh frontend JavaScript entry point in dist/index.html'
    }
    $nativeInputs = @(Get-ChildItem -LiteralPath (Join-Path $Root 'src-tauri/src') -Recurse -File)
    $nativeInputs += @(Get-ChildItem -LiteralPath (Join-Path $Root 'src-tauri/icons') -Recurse -File)
    foreach ($name in @('Cargo.toml','Cargo.lock','build.rs','tauri.conf.json')) {
        $nativeInputs += Get-Item -LiteralPath (Join-Path $Root "src-tauri/$name")
    }
    if (@($nativeInputs | Where-Object LastWriteTimeUtc -gt $Exe.LastWriteTimeUtc).Count) {
        throw 'Native sources are newer than executable; rerun native tests and build'
    }
    if ($Exe.LastWriteTimeUtc -lt $index.LastWriteTimeUtc) {
        throw 'Native executable is older than frontend build; rebuild with custom-protocol'
    }
    foreach ($name in $names) {
        $asset = Get-Item -LiteralPath (Join-Path $Root "dist/assets/$name") -ErrorAction Stop
        if ($asset.PSIsContainer -or $Exe.LastWriteTimeUtc -lt $asset.LastWriteTimeUtc -or !$Embedded.Contains($name)) {
            throw 'Native executable does not embed the current frontend; rebuild with custom-protocol'
        }
    }
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (!$PackageOnly) {
        npm.cmd ci
        if ($LASTEXITCODE) { throw 'npm ci failed' }
        npm.cmd test
        if ($LASTEXITCODE) { throw 'Frontend tests failed' }
        npm.cmd run check
        if ($LASTEXITCODE) { throw 'Frontend check failed' }
        npm.cmd run build
        if ($LASTEXITCODE) { throw 'Frontend build failed' }
        cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol
        if ($LASTEXITCODE) { throw 'Native tests failed' }
        cargo build --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol
        if ($LASTEXITCODE) { throw 'Native build failed' }
    }

    $version = (Get-Content package.json -Raw | ConvertFrom-Json).version
    $manifestVersion = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
    $lockVersion = & node -p "require('./package-lock.json').version"
    if($LASTEXITCODE){throw "Could not read package-lock version"}
    $cargoVersion = [regex]::Match((Get-Content src-tauri/Cargo.toml -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    if($version -notmatch '^\d+\.\d+\.\d+$' -or $manifestVersion -ne $version -or $lockVersion -ne $version -or $cargoVersion -ne $version) {
        throw 'Package, lock, Tauri and Cargo versions differ'
    }
    $name = "CarbonClock-$version-win-x64"
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'src-tauri/target' }
    $build = Join-Path $target 'release'
    $exe = Join-Path $build 'carbonclock.exe'
    $exeInfo = Get-Item -LiteralPath $exe
    if($exeInfo.VersionInfo.ProductVersion -ne $version -or $exeInfo.VersionInfo.FileVersion -ne $version) {throw 'Executable version differs from candidate'}
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $exe).Path)
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664) { throw 'Expected x64 executable' }
    $embedded = [Text.Encoding]::ASCII.GetString($bytes)
    Assert-FrontendProvenance (Get-Location).Path (Get-Item -LiteralPath $exe) $embedded
    $paths = @('LICENSE','README.md','NOTICE.md','QA.md','THIRD_PARTY.md')
    $out = "out/$name"
    if (Test-Path -LiteralPath $out) {
        throw 'Payload already exists. Move the previous versioned payload away before packaging.'
    }
    New-Item -Type Directory -Path "$out/docs/WebView2" -Force | Out-Null
    Copy-Item -LiteralPath $exe -Destination "$out/CarbonClock.exe"
    Copy-Item -LiteralPath $paths -Destination $out
    $assets = @('docs/WebView2/LICENSE.txt','docs/WebView2/NOTICE.txt','docs/WebView2/bindings-MIT.txt','docs/appearance.png','docs/break-escape.png','docs/break-hidden.png','docs/break-visible.png','docs/carbon-clock.png','docs/carbon-clock.svg','docs/confirmation-dark.png','docs/confirmation-light.png','docs/english.png','docs/goals.png','docs/hotkey-editor.png','docs/hotkey-warning.png','docs/intervals.png','docs/light.png','docs/local-backups.png','docs/local-restore.png','docs/mini-000009.png','docs/mini-000010.png','docs/mini-005959.png','docs/mini-010000.png','docs/mini-095959.png','docs/mini-100000.png','docs/mini-1000000.png','docs/mini-995959.png','docs/mini-idle.png','docs/mini-menu.png','docs/mini-pass.png','docs/mini.png','docs/relative.png','docs/schedule.png','docs/settings.png','docs/single.png','docs/stats.png','docs/sync.png','docs/timer.png','docs/welcome.png')
    foreach($asset in $assets) {
        $item = Get-Item -LiteralPath $asset -ErrorAction Stop
        if($item.Attributes -band [IO.FileAttributes]::ReparsePoint -or $item.PSIsContainer) { throw "Unexpected source link: $asset" }
        Copy-Item -LiteralPath $item.FullName -Destination (Join-Path $out $asset)
    }
    $paths += $assets + @('CarbonClock.exe')
    if ($embedded -match 'WebView2Loader\.dll') {
        Copy-Item -LiteralPath (Join-Path $build 'WebView2Loader.dll') -Destination $out
        $paths += 'WebView2Loader.dll'
    }
    $payloadRoot = (Resolve-Path -LiteralPath $out).Path
    $expected = @(foreach ($item in $paths) {
        Get-ChildItem -Path (Join-Path $out $item) -File | ForEach-Object {
            $_.FullName.Substring($payloadRoot.Length + 1).Replace('\','/')
        }
    })
    $actual = @(Get-ChildItem -LiteralPath $payloadRoot -File -Recurse | ForEach-Object {
        $_.FullName.Substring($payloadRoot.Length + 1).Replace('\','/')
    })
    if (@(Compare-Object ($expected | Sort-Object -Unique) ($actual | Sort-Object -Unique)).Count -or
        @(Get-ChildItem -LiteralPath $payloadRoot -Recurse -Force -Attributes ReparsePoint -ErrorAction SilentlyContinue).Count) {
        throw 'Unexpected payload files or reparse points'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    # The ZIP is deliberately a sibling of the installer payload directory.
    $bundleRoot = (Resolve-Path -LiteralPath 'out').Path
    $bundle = Join-Path $bundleRoot "$name.zip"
    $tmp = Join-Path $bundleRoot "$name-$([Guid]::NewGuid()).tmp"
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
