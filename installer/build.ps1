# Builds the RouteWorker Windows release: one portable zip (from 0.4.0 no stand-alone exe is published).
#
#   Usage:   powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1
#   Output:  dist\RouteWorker-<version>-windows-x64.zip   (one folder RouteWorker-<version>\ holding
#                RouteWorker.exe, THIRD-PARTY-NOTICES.txt, LICENSE, LICENSE-lucide.txt, README.md)
#            dist\SHA256SUMS.windows                     (sha256sum format, the zip only)
#
#   -AllowDirty  build from a working tree with uncommitted changes. For testing the script only: the
#                output is marked as a test build and must not be published.
#
# Requires: Rust (MSVC toolchain) with cargo, Node.js, git; all looked up on PATH only. Nothing is installed.
# Steps: checks (RUSTFLAGS unset, clean git tree, tools/check-public.mjs, third-party notices up to date)
#        -> path hiding (--remap-path-prefix, /d1trimfile:) and +crt-static -> cargo build --release --locked
#        -> C runtime import check (installer\check-imports.ps1) -> zip
#        -> user path check of the exe (fails and deletes the zip on any hit) -> SHA256SUMS.windows.
# The environment variables the script sets are restored when it ends.
[CmdletBinding()]
param([switch]$AllowDirty)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$triple = 'x86_64-pc-windows-msvc'
$rustflagsVar = 'CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS'

function Find-Tool {
    param([string]$Name, [string]$Hint)
    $cmd = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $cmd) { throw "$Name was not found on PATH. $Hint" }
    return $cmd.Source
}

function Invoke-Native {
    # Runs a program with ErrorActionPreference Continue: in Windows PowerShell 5.1 a program's stderr
    # line becomes an error record when the output is redirected (e.g. 2>&1 | Tee-Object), and with
    # Stop that would end the script although the program succeeded. Check $LASTEXITCODE after it.
    param([string]$Exe, [string[]]$Arguments)
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $Exe @Arguments } finally { $ErrorActionPreference = $eap }
}

function Get-PackageVersion {
    # `version = "x.y.z"` of the [package] table in Cargo.toml.
    param([string]$Path)
    $section = $null
    foreach ($line in Get-Content -Path $Path) {
        if ($line -match '^\s*\[([^\]]+)\]\s*(#.*)?$') { $section = $Matches[1].Trim(); continue }
        if ($section -eq 'package' -and $line -match '^\s*version\s*=\s*"([^"]+)"') { return $Matches[1] }
    }
    throw "No version in [package] of $Path"
}

function Get-FullPath {
    param([string]$Path)
    return [IO.Path]::GetFullPath($Path).TrimEnd('\')
}

function Get-ShortPath {
    # 8.3 short name of an existing folder, or $null.
    param([string]$Path)
    try {
        $fso = New-Object -ComObject Scripting.FileSystemObject
        return $fso.GetFolder($Path).ShortPath.TrimEnd('\')
    } catch {
        return $null
    }
}

function Find-UserPath {
    # Counts of each needle in the file's bytes, ASCII and UTF-16LE, case-insensitive. Returns hits only.
    param([string]$File, [string[]]$Needles)
    $latin1 = [Text.Encoding]::GetEncoding(28591)
    $text = $latin1.GetString([IO.File]::ReadAllBytes($File))
    $hits = @()
    foreach ($needle in $Needles) {
        $forms = @(
            @{ Encoding = 'ASCII'; Pattern = $needle },
            @{ Encoding = 'UTF-16LE'; Pattern = $latin1.GetString([Text.Encoding]::Unicode.GetBytes($needle)) }
        )
        foreach ($f in $forms) {
            $n = [regex]::Matches($text, [regex]::Escape($f.Pattern), 'IgnoreCase').Count
            if ($n -gt 0) { $hits += ('{0} ({1}): {2}' -f $needle, $f.Encoding, $n) }
        }
    }
    return $hits
}

$saved = @{}
foreach ($var in @($rustflagsVar, 'CFLAGS')) { $saved[$var] = [Environment]::GetEnvironmentVariable($var, 'Process') }
Push-Location $root
try {
    $version = Get-PackageVersion (Join-Path $root 'Cargo.toml')
    Write-Host "== RouteWorker $version"
    if ($AllowDirty) {
        Write-Warning 'TEST BUILD (-AllowDirty): the working tree may hold uncommitted changes. Do not publish this zip.'
    }

    # --- Tools (PATH only: cargo is the rustup proxy) ---
    $cargo = Find-Tool 'cargo' 'Install Rust (https://rustup.rs) or add its bin folder to PATH.'
    $node = Find-Tool 'node' 'Install Node.js or add it to PATH.'
    $git = Find-Tool 'git' 'Install Git or add it to PATH.'

    # --- 1. Checks ---
    # Rustflags from the environment would replace the path hiding below (and any other rustflags).
    foreach ($var in @('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', $rustflagsVar)) {
        $value = [Environment]::GetEnvironmentVariable($var)
        if (-not [string]::IsNullOrEmpty($value)) {
            throw "$var is set ('$value'). It would replace the rustflags this script sets. Clear it and run again."
        }
    }

    Write-Host '== git status'
    $status = Invoke-Native $git @('status', '--porcelain')
    if ($LASTEXITCODE -ne 0) { throw "git status failed (exit code $LASTEXITCODE)" }
    if ($status) {
        if (-not $AllowDirty) {
            $status | ForEach-Object { Write-Host "  $_" }
            throw 'The working tree has uncommitted changes. Commit them first (a release is built from a commit).'
        }
        Write-Warning ('TEST BUILD: {0} uncommitted change(s) in the working tree.' -f @($status).Count)
    }

    Write-Host '== node tools/check-public.mjs'
    Invoke-Native $node @('tools/check-public.mjs')
    if ($LASTEXITCODE -ne 0) { throw "tools/check-public.mjs found problems (exit code $LASTEXITCODE)" }

    Write-Host '== node tools/gen-third-party-notices.mjs --check'
    Invoke-Native $node @('tools/gen-third-party-notices.mjs', '--check')
    if ($LASTEXITCODE -ne 0) {
        throw "Third-party notices check failed (exit code $LASTEXITCODE). If it says STALE, run node tools/gen-third-party-notices.mjs and commit THIRD-PARTY-NOTICES.txt."
    }

    # --- 2. Path hiding: no path of this PC (account name) in the exe ---
    # Folders: cargo home (registry sources), rustup home (std sources), the repository and the target
    # folder (build script output, OUT_DIR; it can be outside the repository via CARGO_TARGET_DIR).
    # rustc applies the last matching --remap-path-prefix, so the target folder comes after the repository.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    $metaJson = (Invoke-Native $cargo @('metadata', '--format-version', '1', '--no-deps', '--locked')) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed (exit code $LASTEXITCODE)" }
    $targetDir = ($metaJson | ConvertFrom-Json).target_directory
    $remap = [ordered]@{
        (Get-FullPath $cargoHome) = '/cargo'
        (Get-FullPath $rustupHome) = '/rustup'
        (Get-FullPath $root) = '/build'
        (Get-FullPath $targetDir) = '/target'
    }
    foreach ($p in $remap.Keys) {
        # The variable is split at spaces, so a folder with a space cannot be remapped this way.
        if ($p -match '\s') { throw "Folder path has a space and cannot be hidden with $rustflagsVar : $p" }
    }
    # +crt-static: the C runtime goes into the exe, so it runs without the Visual C++ Redistributable.
    # .cargo\config.toml sets it too; it is repeated here so that this variable cannot drop it.
    $rustflags = (@('-C target-feature=+crt-static') +
        ($remap.Keys | ForEach-Object { "--remap-path-prefix=$_=$($remap[$_])" })) -join ' '
    [Environment]::SetEnvironmentVariable($rustflagsVar, $rustflags, 'Process')

    # C code compiled by MSVC (no such Windows dependency now): trim the same folders and the profile
    # folder from __FILE__, long and 8.3 short names (a short-name path can reach the compiler).
    New-Item -ItemType Directory -Force $targetDir | Out-Null
    $trim = @()
    foreach ($p in @($env:USERPROFILE) + @($remap.Keys)) {
        $long = Get-FullPath $p
        if ($long -notmatch '\s') { $trim += "/d1trimfile:$long\" }
        $short = Get-ShortPath $long
        if ($short -and $short -ne $long) { $trim += "/d1trimfile:$short\" }
    }
    $cflags = (@($saved['CFLAGS']) + ($trim | Select-Object -Unique) | Where-Object { $_ }) -join ' '
    [Environment]::SetEnvironmentVariable('CFLAGS', $cflags, 'Process')
    Write-Host '== path hiding'
    $remap.Values | ForEach-Object { Write-Host "  --remap-path-prefix=<...>=$_" }
    Write-Host ('  CFLAGS: {0} /d1trimfile: prefixes' -f @($trim | Select-Object -Unique).Count)

    # --- 3. Release build ---
    Write-Host '== cargo build --release --locked'
    Invoke-Native $cargo @('build', '--release', '--locked')
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit code $LASTEXITCODE)" }
    $exe = Join-Path $targetDir 'release\routeworker.exe'
    if (-not (Test-Path $exe)) { throw "Build output not found: $exe" }

    # The exe must not import the C runtime DLLs (VCRUNTIME140.dll, MSVCP140.dll, api-ms-win-crt-*).
    Write-Host '== installer\check-imports.ps1'
    $ps = Join-Path $PSHOME 'powershell.exe'
    Invoke-Native $ps @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
        (Join-Path $PSScriptRoot 'check-imports.ps1'), '-Path', $exe)
    if ($LASTEXITCODE -ne 0) { throw "check-imports.ps1 failed (exit code $LASTEXITCODE): the exe needs the C runtime DLLs." }

    # --- 4. Files of the zip (name in the zip -> file). The notices were checked in step 1. ---
    $shipped = [ordered]@{
        'RouteWorker.exe'         = $exe
        'THIRD-PARTY-NOTICES.txt' = (Join-Path $root 'THIRD-PARTY-NOTICES.txt')
        'LICENSE'                 = (Join-Path $root 'LICENSE')
        'LICENSE-lucide.txt'      = (Join-Path $root 'assets\LICENSE-lucide.txt')
        'README.md'               = (Join-Path $root 'README.md')
    }
    foreach ($name in $shipped.Keys) {
        if (-not (Test-Path $shipped[$name])) { throw "Missing file for the zip: $name" }
    }

    # --- 5. Zip: one top-level folder RouteWorker-<version>/ (as SockWorker). Entries are written with
    # System.IO.Compression so that their names use "/" (Compress-Archive in Windows PowerShell 5.1 can
    # write "\", which breaks extraction on other systems). ---
    Write-Host '== zip'
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force $dist | Out-Null
    $zipName = "RouteWorker-$version-windows-x64.zip"
    $zip = Join-Path $dist $zipName
    $sums = Join-Path $dist 'SHA256SUMS.windows'
    foreach ($old in @($zip, $sums)) { if (Test-Path $old) { Remove-Item $old -Force } }
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::Open($zip, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in $shipped.Keys) {
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $shipped[$name], "RouteWorker-$version/$name",
                [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    } finally {
        $archive.Dispose()
    }

    # --- 6. User path check of the exe: no profile path, account name or AppData folder ---
    Write-Host '== user path check'
    $needles = @('C:\Users\', 'C:/Users/', '\AppData\', '/AppData/')
    if ($env:USERNAME) { $needles += $env:USERNAME }
    $hits = @(Find-UserPath -File $exe -Needles $needles)
    if ($hits.Count -gt 0) {
        Remove-Item $zip -Force
        $hits | ForEach-Object { Write-Host "  $_" }
        throw "The exe contains a path of this PC ($($hits.Count) kind(s) of hit above). The zip was deleted."
    }
    Write-Host ('  0 hits ({0} needles, ASCII and UTF-16LE)' -f $needles.Count)

    # --- 7. SHA256SUMS.windows (sha256sum format, LF) ---
    $hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($sums, "$hash  $zipName`n", (New-Object Text.UTF8Encoding($false)))

    # --- Summary ---
    $item = Get-Item $zip
    Write-Host ''
    Write-Host '== Done'
    Write-Host $item.FullName
    Write-Host ('  size:   {0:N0} bytes ({1:N1} MB)' -f $item.Length, ($item.Length / 1MB))
    Write-Host ('  sha256: {0}' -f $hash)
    Write-Host ('  files:  {0}' -f (($shipped.Keys | ForEach-Object { "RouteWorker-$version/$_" }) -join ', '))
    Write-Host $sums
    if ($AllowDirty) {
        Write-Warning 'TEST BUILD (-AllowDirty): built from a working tree that may hold uncommitted changes. Do not publish this zip.'
    }
} finally {
    foreach ($var in $saved.Keys) { [Environment]::SetEnvironmentVariable($var, $saved[$var], 'Process') }
    Pop-Location
}
