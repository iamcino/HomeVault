# Installs, updates and removes Home Vault for real, for the account that runs
# this. Meant for a computer that is thrown away afterwards.
#
#   packaging/windows/setup.ps1 -Programs target/debug
#   packaging/windows/test-setup.ps1
param([string]$Out = "target/package")
$ErrorActionPreference = "Stop"

$folder = "$env:LOCALAPPDATA\Programs\Home Vault"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Home Vault"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Home Vault.lnk"
$vault = "$env:APPDATA\home-vault"
$setup = (Get-Item "$Out/HomeVault-Setup-*.exe").FullName

function Check($what, $is) {
    if (!$is) { throw "wrong: $what" }
    Write-Host "ok: $what"
}
function Run($program, $arguments) {
    $run = Start-Process $program $arguments -PassThru
    if (!$run.WaitForExit(120000)) { $run.Kill(); throw "$program does not end" }
    $run.ExitCode
}
function Path { (Get-Item HKCU:\Environment).GetValue("Path", "", "DoNotExpandEnvironmentNames") }

if (Test-Path $entry) { throw "Home Vault is installed here already" }
$before = Path

Check "a wrong word is refused" ((Run $setup "--wrong") -eq 2)
Check "it installs" ((Run $setup "--silent") -eq 0)
foreach ($name in "home-vault.exe", "hv.exe", "uninstall-home-vault.exe", "LICENSE") {
    Check "$name is there" (Test-Path "$folder\$name")
}
$about = Get-ItemProperty $entry
Check "Windows lists it" ($about.DisplayName -eq "Home Vault" -and $about.DisplayVersion)
$target = (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath
Check "the Start menu opens it" ($target -eq "$folder\home-vault.exe")
Check "terminals find hv" ((Path).Split(";") -contains $folder)
& "$folder\hv.exe" --version
Check "hv runs" ($LASTEXITCODE -eq 0)

# An update while a program without a window runs.
New-Item -ItemType Directory -Force $vault | Out-Null
Set-Content "$vault\kept.txt" "mine"
$running = Start-Process "$folder\hv.exe" "broker" -PassThru -WindowStyle Hidden
Start-Sleep 1
Check "the broker runs" (!$running.HasExited)
Check "it updates" ((Run $setup "--silent") -eq 0)
Check "the old broker ended" $running.WaitForExit(1000)
Check "nothing old is left" (!(Get-ChildItem $folder -Filter "*old-home-vault*"))
Check "hv is in the list once" (@((Path).Split(";") -eq $folder).Count -eq 1)

# An update while something else reads the old program, so it cannot be deleted.
$held = [IO.File]::Open("$folder\hv.exe", "Open", "Read", "ReadWrite, Delete")
Check "it updates past a file in use" ((Run $setup "--silent") -eq 0)
$held.Close()
Check "the next one cleans up" ((Run $setup "--silent") -eq 0)
Check "nothing old is left again" (!(Get-ChildItem $folder -Filter "*old-home-vault*"))

# When a file cannot be replaced, everything stays as it was and the log says why.
$sum = (Get-FileHash "$folder\home-vault.exe").Hash
$held = [IO.File]::Open("$folder\hv.exe", "Open", "Read", "Read")
Check "a locked file stops it" ((Run $setup "--silent") -eq 5)
$held.Close()
Check "the app is as before" ((Get-FileHash "$folder\home-vault.exe").Hash -eq $sum)
Check "the log says why" ((Get-Content "$vault\update.log" -Raw) -match "files: ")
Check "it updates after that" ((Run $setup "--silent") -eq 0)

# As the app does it: a window that starts by itself and opens the app again.
function Apps { @(Get-Process home-vault -ErrorAction Ignore | Where-Object Path -eq "$folder\home-vault.exe") }
$running = Start-Process "$folder\home-vault.exe" "--hidden" -PassThru
Start-Sleep 2
Check "the app updates itself" ((Run $setup "--update") -eq 0)
Check "the old app ended" $running.WaitForExit(1000)
Start-Sleep 2
Check "the app is open again" ((Apps).Count -eq 1)
Apps | Stop-Process -Force
Apps | ForEach-Object { $_.WaitForExit(5000) } | Out-Null

# The app adds this when it is to start by itself.
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (!(Test-Path $run)) { New-Item $run | Out-Null }
Set-ItemProperty $run "Home Vault" "`"$folder\home-vault.exe`" --hidden"

# Never back to an older version.
Set-ItemProperty $entry DisplayVersion "999.0.0"
Check "a newer version stays" ((Run $setup "--silent") -eq 4)

Check "it is removed" ((Run "$folder\uninstall-home-vault.exe" "--silent") -eq 0)
Check "the folder is gone" (!(Test-Path $folder))
Check "Windows forgot it" (!(Test-Path $entry))
Check "nothing starts at login" (!(Get-ItemProperty $run)."Home Vault")
Check "the Start menu is as before" (!(Test-Path $link))
Check "the list of folders is as before" ((Path).TrimEnd(";") -eq $before.TrimEnd(";"))
Check "what is mine stays" ((Get-Content "$vault\kept.txt") -eq "mine")
