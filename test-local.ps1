# Tries the store on this PC against a local, signed test catalog made from the .app files
# that chitanka-lib and comics-reader already built (..\chitanka-lib\dist, ..\comics-reader\dist).
# Installs go into a simulated reader folder (test-repo\ext1), never onto the PC itself.
# Add -Shots to save screenshots of install / remove instead of opening a window.
param([switch]$Shots)
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
cargo build --release -p bgstore -p bgstore-publish
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$pub = ".\target\release\bgstore-publish.exe"
$repo = "$PSScriptRoot\test-repo"
& $pub release --meta examples\chitanka-lib.store.json --version 0.1.0 --file ..\chitanka-lib\dist\chitanka.app `
    --url-prefix "$repo\chitanka-lib" --out "$repo\chitanka-lib"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $pub release --meta examples\comics-reader.store.json --version 0.1.0 --file ..\comics-reader\dist\comics-reader.app `
    --url-prefix "$repo\comics-reader" --out "$repo\comics-reader"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
@'
{ "format": 1, "apps": [
  { "id": "chitanka-lib", "manifest": "chitanka-lib/manifest.json" },
  { "id": "comics-reader", "manifest": "comics-reader/manifest.json" }
] }
'@ | ForEach-Object { [IO.File]::WriteAllText("$repo\catalog.json", $_) }
$storeArgs = @("--root", "$repo\ext1", "--catalog", "$repo\catalog.json")
if ($Shots) { $storeArgs += @("--shots", "$repo\shots") }
& .\target\release\bgstore.exe @storeArgs
