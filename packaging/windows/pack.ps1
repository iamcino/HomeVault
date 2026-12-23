# Makes the Windows package from programs that are built already.
#
#   cargo build --release --bin hv --bin home-vault
#   packaging/windows/pack.ps1
#
# The package is not signed. Windows 11 installs it for a trial, from a
# PowerShell that runs as administrator:
#
#   Add-AppxPackage -AllowUnsigned home-vault.msix
param(
    [string]$Programs = "target/release",
    [string]$Out = "target/package",
    # Unsigned packages must have this number in the publisher. A signed one
    # needs exactly the subject of its certificate.
    [string]$Publisher = "CN=Cino, OID.2.25.311729368913984317654407730594956997722=1",
    # Leaves out the .msix, to register the folder instead.
    [switch]$FolderOnly
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot/../.."
$version = (Select-String -Path "$root/Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)').Matches[0].Groups[1].Value

$folder = "$Out/files"
if (Test-Path $folder) { Remove-Item -Recurse $folder }
New-Item -ItemType Directory "$folder/images" | Out-Null
Copy-Item "$Programs/hv.exe", "$Programs/home-vault.exe", "$root/LICENSE" $folder
Copy-Item "$PSScriptRoot/images/*.png" "$folder/images"
$manifest = Get-Content -Raw "$PSScriptRoot/AppxManifest.xml"
$manifest = $manifest -creplace '"PUBLISHER"', "`"$Publisher`"" -creplace '"VERSION"', "`"$version.0`"" -creplace '"ARCH"', '"x64"'
Set-Content -Encoding utf8 "$folder/AppxManifest.xml" $manifest
if ($FolderOnly) { return }

$kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe"
$makeappx = Get-ChildItem $kits | Sort-Object FullName | Select-Object -Last 1
if (!$makeappx) { throw "makeappx.exe comes with the Windows SDK, which is not here" }
& $makeappx pack /o /d $folder /p "$Out/home-vault.msix"
if ($LASTEXITCODE) { throw "makeappx failed" }
