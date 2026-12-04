$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-gnu'
$manifest = Join-Path $root 'native\Cargo.toml'
$paths = $ExecutionContext.SessionState.Path
$cargoHome = if ($env:CARGO_HOME) { $paths.GetUnresolvedProviderPathFromPSPath($env:CARGO_HOME) } else { Join-Path $HOME '.cargo' }
$targetDir = if ($env:CARGO_TARGET_DIR) { $paths.GetUnresolvedProviderPathFromPSPath($env:CARGO_TARGET_DIR) } else { Join-Path $root 'native\target' }

# Panic locations should name the source, not the machine or user that built it.
# rustc matches path prefixes textually; Cargo can pass either slash style on Windows.
function Get-RemapFlags([string]$from, [string]$to) {
    "--remap-path-prefix=$from=$to"
    "--remap-path-prefix=$($from.Replace('\', '/'))=$to"
}

$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$previousPath = $env:Path
try {
    # Cargo's unit separator preserves flags that contain paths with spaces.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        if ($previousFlags) { $previousFlags } elseif ($env:RUSTFLAGS) { $env:RUSTFLAGS.Trim() -split '\s+' }
        Get-RemapFlags $root '/office-preview'
        Get-RemapFlags $cargoHome '/cargo'
        Get-RemapFlags $targetDir '/target'
    ) -join [char]31

    $sysroot = rustup run --install "stable-$target" rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw "Cannot locate the Windows GNU toolchain." }
    $llvmBin = Join-Path $sysroot "lib\rustlib\$target\bin"
    $llvmAr = Join-Path $llvmBin 'llvm-ar.exe'
    if (-not (Test-Path -LiteralPath $llvmAr)) {
        rustup component add --toolchain "stable-$target" llvm-tools
        if ($LASTEXITCODE -ne 0) { throw "Cannot install Rust's LLVM import-library tool." }
    }
    # LLVM's archive driver selects dlltool mode by its executable name. Unlike GNU
    # dlltool from rustup it does not require a separately installed MinGW assembler.
    $hostTools = Join-Path $targetDir 'host-tools'
    [void][System.IO.Directory]::CreateDirectory($hostTools)
    Copy-Item -LiteralPath $llvmAr -Destination (Join-Path $hostTools 'dlltool.exe') -Force
    $env:Path = "$hostTools;$sysroot\bin;$llvmBin;$previousPath"
    rustup run "stable-$target" cargo build --locked --release --manifest-path $manifest --target $target --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw "Renderer build failed (exit $LASTEXITCODE)." }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    $env:Path = $previousPath
}

$bin = Join-Path $root 'bin\windows'
[void][System.IO.Directory]::CreateDirectory($bin)
Copy-Item -LiteralPath (Join-Path $targetDir "$target\release\office-preview.exe") -Destination (Join-Path $bin 'office-preview.exe') -Force
