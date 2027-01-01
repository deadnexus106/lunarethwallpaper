[CmdletBinding()]
param(
    [string]$InnoCompiler = $env:LUNARETH_ISCC
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$maxSetupBytes = 13631488 # 13 MiB
function Resolve-InnoCompiler {
    param([string]$ExplicitPath)

    if ($ExplicitPath) {
        if (Test-Path -LiteralPath $ExplicitPath -PathType Leaf) {
            return (Resolve-Path -LiteralPath $ExplicitPath).Path
        }
        throw "ISCC.exe was not found at '$ExplicitPath'."
    }

    $foundCommand = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($foundCommand -and (Test-Path -LiteralPath $foundCommand.Source -PathType Leaf)) {
        return $foundCommand.Source
    }

    $candidates = New-Object System.Collections.Generic.List[string]
    foreach ($base in @(
        "C:\Program Files (x86)\Inno Setup 7",
        "C:\Program Files\Inno Setup 7",
        "C:\Program Files (x86)\Inno Setup 6",
        "C:\Program Files\Inno Setup 6"
    )) {
        $candidates.Add((Join-Path $base "ISCC.exe"))
    }
    if ($env:LOCALAPPDATA) {
        $localPrograms = Join-Path $env:LOCALAPPDATA "Programs"
        if (Test-Path -LiteralPath $localPrograms -PathType Container) {
            Get-ChildItem -LiteralPath $localPrograms -Directory -Filter "Inno Setup*" -ErrorAction SilentlyContinue |
                Sort-Object Name -Descending |
                ForEach-Object { $candidates.Add((Join-Path $_.FullName "ISCC.exe")) }
        }
    }

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }

    throw "ISCC.exe was not found on PATH or standard Inno Setup 6/7 install paths. Pass -InnoCompiler or set LUNARETH_ISCC."
}

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$target = "x86_64-pc-windows-msvc"
$release = Join-Path $root "target\$target\release"
$dist = [System.IO.Path]::GetFullPath((Join-Path $root "dist"))
$stage = [System.IO.Path]::GetFullPath((Join-Path $dist "Lunareth-Release"))
$script = Join-Path $PSScriptRoot "Lunareth.iss"
$setupExe = Join-Path $dist "Lunareth-Setup.exe"

$InnoCompiler = Resolve-InnoCompiler -ExplicitPath $InnoCompiler
$baseFiles = [ordered]@{}
foreach ($name in @("LICENSE", "THIRD-PARTY-NOTICES.txt")) {
    $baseFiles[$name] = (Resolve-Path -LiteralPath (Join-Path $root $name)).Path
}

# Keep local source paths out of Rust panic messages in shipped executables,
# and preserve static CRT linking (CARGO_ENCODED_RUSTFLAGS overrides .cargo/config.toml).
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
$flags = if ($originalFlags) { $originalFlags -split [char]31 } else { $env:RUSTFLAGS -split '\s+' }
try {
    $env:CARGO_ENCODED_RUSTFLAGS = (@($flags) + @(
        "-C",
        "target-feature=+crt-static",
        "--remap-path-prefix=$HOME=/home",
        "--remap-path-prefix=$root=/Lunareth"
    ) | Where-Object { $_ }) -join [char]31
    & cargo build --manifest-path (Join-Path $root "Cargo.toml") --target-dir (Join-Path $root "target") --workspace --release --locked --target $target
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
}
if ($LASTEXITCODE -ne 0) {
    throw "Cargo release build failed with exit code $LASTEXITCODE"
}

foreach ($exe in @("lunareth-daemon.exe", "lunareth-studio.exe")) {
    $baseFiles[$exe] = (Resolve-Path -LiteralPath (Join-Path $release $exe)).Path
}

$baseFiles["lunareth-mint.ico"] = (Resolve-Path -LiteralPath (Join-Path $root "assets\brand\lunareth_app.ico")).Path

# The staging folder is generated output, never user data.
if (Test-Path -LiteralPath $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null
foreach ($name in $baseFiles.Keys) {
    Copy-Item -LiteralPath $baseFiles[$name] -Destination (Join-Path $stage $name) -Force
}
& $InnoCompiler $script
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup compiler failed with exit code $LASTEXITCODE"
}

$finalSetup = Get-Item -LiteralPath $setupExe
Write-Host ("Final Lunareth-Setup.exe: {0:N0} bytes ({1:N2} MiB)" -f $finalSetup.Length, ($finalSetup.Length / 1MB))
if ($finalSetup.Length -gt $maxSetupBytes) {
    throw ("Lunareth-Setup.exe exceeds 13 MiB limit: {0} bytes > {1} bytes" -f $finalSetup.Length, $maxSetupBytes)
}

$finalSetup | Select-Object FullName, Length, LastWriteTime
