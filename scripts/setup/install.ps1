# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Installs what is missing to build the app on Windows.
# Usage, as Administrator: powershell -ExecutionPolicy Bypass -File scripts\setup\install.ps1

#Requires -Version 5
#Requires -RunAsAdministrator

$ErrorActionPreference = "Stop"

function Write-Info([string]$Message) { Write-Host "> $Message" -ForegroundColor Cyan }
function Write-Done([string]$Message) { Write-Host "OK $Message" -ForegroundColor Green }
function Test-Command([string]$Name) { [bool](Get-Command $Name -ErrorAction SilentlyContinue) }

# A program installed now is on the PATH of the next terminal, not of this one.
function Update-Path {
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
}

# PowerShell doesn't stop when a program fails, only when a cmdlet does.
function Assert-Success([string]$What, [int[]]$Allowed = @(0)) {
    if ($LASTEXITCODE -notin $Allowed) {
        Write-Host "$What failed with code $LASTEXITCODE" -ForegroundColor Red
        exit 1
    }
}

function Install-Chocolatey {
    Write-Info "Installing Chocolatey"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Invoke-Expression ((New-Object Net.WebClient).DownloadString("https://community.chocolatey.org/install.ps1"))
    Update-Path
}

function Install-Package([string]$Name, [string[]]$Options = @()) {
    if (-not (Test-Command choco)) { Install-Chocolatey }
    Write-Info "Installing $Name"
    # Only what is missing gets here, also when Chocolatey remembers installing it.
    choco install $Name -y --no-progress --force @Options
    # 1641 and 3010 mean installed, and that Windows wants a restart.
    Assert-Success $Name @(0, 1641, 3010)
    Update-Path
}

# An installer can end well and leave nothing: look again before saying it is there.
function Confirm-Tool([string]$Name, [scriptblock]$Present, [scriptblock]$Install) {
    if (-not (& $Present)) {
        & $Install
        if (-not (& $Present)) {
            Write-Host "$Name is still missing after its installation" -ForegroundColor Red
            exit 1
        }
    }
    Write-Done $Name
}

Confirm-Tool "Visual Studio Build Tools with C++" {
    $vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    (Test-Path $vsWhere) -and (& $vsWhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
} {
    Install-Package visualstudio2022buildtools @("--params", "--add Microsoft.VisualStudio.Workload.VCTools;includeRecommended")
}

Confirm-Tool "WebView2 Runtime" {
    Test-Path "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
} {
    Install-Package webview2-runtime
}

Confirm-Tool "Node.js" { Test-Command node } { Install-Package nodejs-lts }
node (Join-Path $PSScriptRoot "..\lib\check-node.mjs")
Assert-Success "The check of Node.js"

Confirm-Tool "Rust" { (Test-Command rustc) -and (rustc --version) } {
    Write-Info "Installing Rust"
    $rustup = Join-Path $env:TEMP "rustup-init.exe"
    Invoke-WebRequest -Uri "https://win.rustup.rs/x86_64" -OutFile $rustup
    & $rustup -y
    Assert-Success "Rust"
    Remove-Item $rustup -Force
    Update-Path
}

Write-Info "Next, in a new terminal: npm install, then npm run tauri:dev"
