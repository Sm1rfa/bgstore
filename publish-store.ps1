# Makes a signed release of the store itself in release\ (zip + manifest.json + manifest.json.sig).
# Usage:  .\publish-store.ps1 -Version 1.0.0 -Repo Sm1rfa/bgstore
# Then attach the three files to the GitHub release v<Version> of that repository.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$Repo
)
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
& .\build-pocketbook.ps1
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo run --release -p bgstore-publish -- release --meta store.json --version $Version --github $Repo `
    --file dist\bgstore.app=bgstore.app --file dist\bgstore\bgstore=bgstore/bgstore --out release
