# Builds the store for PocketBook (ARMv7 Linux, glibc 2.17+) into dist\:
#   dist\bgstore.app        the launcher script (shown in the Applications menu)
#   dist\bgstore\bgstore    the program
# One-time setup (the same toolchain as chitanka-lib and comics-reader):
#   pip install --user ziglang ; cargo install cargo-zigbuild ; rustup target add armv7-unknown-linux-gnueabi
$ErrorActionPreference = "Continue"
$zig = python -c "import ziglang,os;print(os.path.dirname(ziglang.__file__))"
$env:PATH = "$zig;$env:PATH"
Set-Location $PSScriptRoot
cargo zigbuild --release -p bgstore --target armv7-unknown-linux-gnueabi.2.17
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force dist\bgstore | Out-Null
Copy-Item target\armv7-unknown-linux-gnueabi\release\bgstore dist\bgstore\bgstore -Force
# keep the launcher's LF line endings exactly as they are
[IO.File]::WriteAllBytes("$PSScriptRoot\dist\bgstore.app", [IO.File]::ReadAllBytes("$PSScriptRoot\launcher\bgstore.app"))
Write-Host "Built dist\bgstore.app and dist\bgstore\bgstore - copy both into the reader's applications folder."
