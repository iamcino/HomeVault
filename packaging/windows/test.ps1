# Installs the package on this computer, looks whether Windows can start what
# it needs, and removes it again. Meant for CI. Needs developer mode.
param([string]$Programs = "target/debug")
$ErrorActionPreference = "Stop"
$class = "5e0b5b0e-8a3c-4c0f-9f35-6d1f2a7c4b91"

& "$PSScriptRoot/pack.ps1" -Programs $Programs -Publisher "CN=Cino"
& "$PSScriptRoot/pack.ps1" -Programs $Programs -Publisher "CN=Cino" -Out "target/loose" -FolderOnly
Add-AppxPackage -Register "target/loose/files/AppxManifest.xml"
try {
    $names = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
    $said = & "$names\hv.exe" --version
    if ($said -notlike "hv *") { throw "hv.exe said: $said" }

    # The way Windows starts the app when a site asks for a passkey.
    $object = [Activator]::CreateInstance([Type]::GetTypeFromCLSID($class))
    if (!$object) { throw "the app gave no authenticator" }
    # The question comes after the start, so the app has to wait for it.
    Start-Sleep 3
    $running = Get-CimInstance Win32_Process -Filter "Name = 'home-vault.exe'"
    if ("$($running.CommandLine)" -notlike "*-PluginActivated*") {
        # Says why it stopped, which nobody can see when Windows starts it.
        $app = Start-Process "target/loose/files/home-vault.exe" "-PluginActivated" -PassThru -NoNewWindow -RedirectStandardError "target/loose/why.txt"
        Start-Sleep 5
        $why = "still running after 5 seconds"
        if ($app.HasExited) { $why = "ended with $($app.ExitCode): $(Get-Content -Raw target/loose/why.txt)" }
        throw "the app did not stay for the question: $($running.CommandLine). Started by hand: $why"
    }
    "The package works: $said, and Windows gets the authenticator."
} finally {
    Get-Process home-vault, hv -ErrorAction SilentlyContinue | Stop-Process
    Get-AppxPackage Cino.HomeVault | Remove-AppxPackage
}
