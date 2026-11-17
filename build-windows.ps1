$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error 'Cargo is not installed. Use GitHub Actions Windows build to create an EXE without installing Rust locally.'
    exit 1
}

Write-Host 'Running tests...'
cargo test --all-targets
if ($LASTEXITCODE -ne 0) {
    throw "Cargo test failed with exit code $LASTEXITCODE"
}

Write-Host 'Building release executable...'
cargo build --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) {
    throw "Cargo build failed with exit code $LASTEXITCODE"
}

$exe = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-msvc\release\mattermost-lite-rust.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    throw "Build did not produce expected executable: $exe"
}

$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
Write-Host "Build completed: $exe"
Write-Host "SHA256: $hash"
