# Makes the installer from programs that are built already.
#
#   cargo build --release --bin hv --bin home-vault --bin home-vault-setup --bin pack-setup
#   packaging/windows/setup.ps1
param(
    [string]$Programs = "target/release",
    [string]$Out = "target/package"
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot/../.."
$version = (Select-String -Path "$root/Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)').Matches[0].Groups[1].Value
New-Item -ItemType Directory -Force $Out | Out-Null
& "$Programs/pack-setup.exe" "$Programs/home-vault-setup.exe" "$Out/HomeVault-Setup-$version-x64.exe" `
    "$Programs/home-vault.exe" "$Programs/hv.exe" "$root/LICENSE"
if ($LASTEXITCODE) { throw "the installer could not be packed" }
