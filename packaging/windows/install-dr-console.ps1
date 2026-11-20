<#
.SYNOPSIS
Installs Evidence Console for the current user and adds a desktop shortcut
and a Start-menu entry.

.DESCRIPTION
Copies dr-console.exe to %LOCALAPPDATA%\Programs\Evidence Console. Needs no
administrator rights and changes no system setting. Run from the folder that
holds dr-console.exe:

    powershell -ExecutionPolicy Bypass -File .\install-dr-console.ps1

An unsigned executable shows "Windows protected your PC" on first launch;
choose "More info", then "Run anyway". A code-signing certificate removes
that prompt.
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot 'dr-console.exe')
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "dr-console.exe was not found at $Exe. Pass -Exe <path>."
}

$dest = Join-Path $env:LOCALAPPDATA 'Programs\Evidence Console'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$target = Join-Path $dest 'dr-console.exe'
Copy-Item -LiteralPath $Exe -Destination $target -Force

$shell = New-Object -ComObject WScript.Shell
$places = @(
    [Environment]::GetFolderPath('Desktop'),
    [Environment]::GetFolderPath('Programs')
)
foreach ($dir in $places) {
    $link = $shell.CreateShortcut((Join-Path $dir 'Evidence Console.lnk'))
    $link.TargetPath = $target
    # The console resolves every path from the workspace it asks for, never
    # from this folder, so the working directory is only where it starts.
    $link.WorkingDirectory = $dest
    $link.IconLocation = "$target,0"
    $link.Description = 'Evidence Console'
    $link.Save()
}

Write-Host "Installed to $dest."
Write-Host 'Shortcuts added to the desktop and the Start menu.'
