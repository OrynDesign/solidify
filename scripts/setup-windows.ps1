# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

<#
.SYNOPSIS
    Checks - and, unless told otherwise, installs - what is needed to build Solidify on Windows.

.DESCRIPTION
    Solidify needs three tools that Cargo cannot install by itself:
      1. Git
      2. rustup (the Rust installer), plus the Rust version named in rust-toolchain.toml
      3. the Visual Studio Build Tools with the "Desktop development with C++" workload
         (they provide the MSVC linker)

    Rust libraries are downloaded by Cargo on the first build, nothing else is needed.

    Run it through setup-windows.cmd, which avoids PowerShell's execution policy:
        scripts\setup-windows.cmd -Check     only report what is missing
        scripts\setup-windows.cmd            install what is missing, then build and test

    Missing tools are installed with winget. The Build Tools are several GB and the
    Visual Studio installer asks for administrator rights.

    Exit codes: 0 everything ready, 1 something is missing (-Check), 2 a step failed.

.PARAMETER Check
    Only report what is missing; install nothing.

.PARAMETER SkipBuild
    Do not run the smoke test (cargo test and a debug build of the GUI) at the end.
#>
[CmdletBinding()]
param(
    [switch]$Check,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

# ---------------------------------------------------------------- output helpers

function Write-Step([string]$Text) {
    Write-Host ''
    Write-Host "== $Text" -ForegroundColor Cyan
}

function Write-State([string]$Label, [bool]$Present, [string]$Detail) {
    if ($Present) {
        Write-Host ('[ ok ] {0}' -f $Label) -ForegroundColor Green
    } else {
        Write-Host ('[ -- ] {0}: missing ({1})' -f $Label, $Detail) -ForegroundColor Yellow
    }
}

# ---------------------------------------------------------------- detection

function Update-SessionPath {
    # Tools installed during this run are not on this session's PATH yet: reload it.
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    $env:Path = (@($machine, $user, $cargoBin, $env:Path) | Where-Object { $_ }) -join ';'
}

function Test-Command([string]$Name) {
    return [bool](Get-Command $Name -ErrorAction SilentlyContinue)
}

function Test-MsvcBuildTools {
    # vswhere ships with every Visual Studio installer, Build Tools included.
    $programFiles = ${env:ProgramFiles(x86)}
    if (-not $programFiles) { return $false }
    $vswhere = Join-Path $programFiles 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path $vswhere)) { return $false }
    $found = & $vswhere -latest -products '*' `
        -requires 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64' `
        -property installationPath
    return [bool]$found
}

function Get-ToolchainSpec {
    $file = Join-Path $script:RepoRoot 'rust-toolchain.toml'
    if (-not (Test-Path $file)) { throw "rust-toolchain.toml not found in $($script:RepoRoot)" }
    $text = Get-Content -Raw -Path $file
    if (-not ($text -match '(?m)^\s*channel\s*=\s*"([^"]+)"')) {
        throw 'No "channel" found in rust-toolchain.toml'
    }
    $channel = $Matches[1]
    $components = @()
    if ($text -match '(?m)^\s*components\s*=\s*\[([^\]]*)\]') {
        $components = @([regex]::Matches($Matches[1], '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
    }
    return @{ Channel = $channel; Components = $components }
}

function Test-RustToolchain($Spec) {
    if (-not (Test-Command 'rustup')) { return $false }
    $toolchains = @(& rustup toolchain list)
    if (-not ($toolchains | Where-Object { $_ -like "$($Spec.Channel)-*" })) { return $false }
    $installed = @(& rustup component list --installed --toolchain $Spec.Channel)
    foreach ($component in $Spec.Components) {
        if (-not ($installed | Where-Object { $_ -like "$component-*" })) { return $false }
    }
    return $true
}

# ---------------------------------------------------------------- installation

function Invoke-Tool([string]$File, [string[]]$Arguments) {
    # Native tools print progress on stderr: do not let that abort the script.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $File @Arguments | Out-Host
        return $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
}

function Install-WithWinget([string]$Id, [string]$Label, [string[]]$Extra = @()) {
    Write-Host "Installing $Label with winget ($Id)..."
    $arguments = @('install', '-e', '--id', $Id,
                   '--accept-package-agreements', '--accept-source-agreements') + $Extra
    $code = Invoke-Tool 'winget' $arguments
    if ($code -ne 0) {
        # winget also returns non-zero for "already installed": the re-check decides.
        Write-Host "winget returned exit code $code for $Label; re-checking." -ForegroundColor Yellow
    }
    Update-SessionPath
}

function Install-RustToolchain($Spec) {
    Write-Host "Installing Rust $($Spec.Channel) with rustup..."
    $arguments = @('toolchain', 'install', $Spec.Channel, '--profile', 'minimal')
    foreach ($component in $Spec.Components) { $arguments += @('--component', $component) }
    $code = Invoke-Tool 'rustup' $arguments
    if ($code -ne 0) { Write-Host "rustup returned exit code $code; re-checking." -ForegroundColor Yellow }
}

function Test-Admin {
    $principal = New-Object Security.Principal.WindowsPrincipal(
        [Security.Principal.WindowsIdentity]::GetCurrent())
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# ---------------------------------------------------------------- main

if ($env:OS -ne 'Windows_NT') { throw 'This script is for Windows.' }

$script:RepoRoot = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path (Join-Path $script:RepoRoot 'Cargo.toml'))) {
    throw "Cargo.toml not found in $($script:RepoRoot) - run this script from a clone of the repository."
}
Set-Location $script:RepoRoot

if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    Write-Warning 'Only 64-bit Intel/AMD Windows is tested; the static C runtime setting is not applied on other architectures.'
}

Update-SessionPath
$spec = Get-ToolchainSpec

Write-Step "Checking the tools (repository: $($script:RepoRoot))"
$hasGit = Test-Command 'git'
$hasRustup = Test-Command 'rustup'
$hasMsvc = Test-MsvcBuildTools
$hasToolchain = Test-RustToolchain $spec
Write-State 'Git' $hasGit 'winget id Git.Git'
Write-State 'rustup' $hasRustup 'winget id Rustlang.Rustup'
Write-State 'Visual Studio Build Tools (C++)' $hasMsvc 'winget id Microsoft.VisualStudio.BuildTools'
Write-State "Rust $($spec.Channel) ($($spec.Components -join ', '))" $hasToolchain 'installed with rustup'

$allPresent = $hasGit -and $hasRustup -and $hasMsvc -and $hasToolchain

if (-not $allPresent) {
    if ($Check) {
        Write-Host ''
        Write-Host 'Something is missing. Run this script without -Check to install it.' -ForegroundColor Yellow
        exit 1
    }

    if (-not (Test-Command 'winget')) {
        Write-Host ''
        Write-Host 'winget is not available (it ships with Windows 10 1809+ and Windows 11 as "App Installer").' -ForegroundColor Red
        Write-Host 'Install the missing tools by hand, then run this script again:'
        Write-Host '  Git:                      https://git-scm.com/download/win'
        Write-Host '  rustup:                   https://rustup.rs'
        Write-Host '  Visual Studio Build Tools: https://visualstudio.microsoft.com/downloads/  (select "Desktop development with C++")'
        exit 2
    }

    Write-Step 'Installing what is missing'
    if (-not $hasGit) { Install-WithWinget 'Git.Git' 'Git' }
    if (-not $hasMsvc) {
        if (-not (Test-Admin)) {
            Write-Host 'The Visual Studio installer will ask for administrator rights (UAC): please accept.' -ForegroundColor Yellow
        }
        Write-Host 'The Build Tools are several GB: this can take a while.'
        Install-WithWinget 'Microsoft.VisualStudio.BuildTools' 'Visual Studio Build Tools' `
            @('--override', '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
    }
    if (-not $hasRustup) { Install-WithWinget 'Rustlang.Rustup' 'rustup' }
    if (Test-Command 'rustup') { Install-RustToolchain $spec }

    Write-Step 'Checking again'
    $hasGit = Test-Command 'git'
    $hasRustup = Test-Command 'rustup'
    $hasMsvc = Test-MsvcBuildTools
    $hasToolchain = Test-RustToolchain $spec
    Write-State 'Git' $hasGit 'not found after installing'
    Write-State 'rustup' $hasRustup 'not found after installing'
    Write-State 'Visual Studio Build Tools (C++)' $hasMsvc 'not found after installing'
    Write-State "Rust $($spec.Channel) ($($spec.Components -join ', '))" $hasToolchain 'not found after installing'

    if (-not ($hasGit -and $hasRustup -and $hasMsvc -and $hasToolchain)) {
        Write-Host ''
        Write-Host 'Not everything could be installed. If a tool was installed just now, close this window,' -ForegroundColor Red
        Write-Host 'open a new one (or restart Windows if the Build Tools ask for it) and run the script again.' -ForegroundColor Red
        exit 2
    }
}

Write-Host ''
Write-Host 'All the tools are in place.' -ForegroundColor Green

if ($Check -or $SkipBuild) { exit 0 }

Write-Step 'Smoke test: cargo test'
if ((Invoke-Tool 'cargo' @('test')) -ne 0) {
    Write-Host 'cargo test failed.' -ForegroundColor Red
    exit 2
}

Write-Step 'Smoke test: building the GUI (debug, a few minutes the first time)'
if ((Invoke-Tool 'cargo' @('build', '-p', 'solidify-gui')) -ne 0) {
    Write-Host 'Building the GUI failed.' -ForegroundColor Red
    exit 2
}

Write-Host ''
Write-Host 'Ready. Next:' -ForegroundColor Green
Write-Host '  cargo run -p solidify-gui                         GUI (debug build, console shows errors)'
Write-Host '  cargo run -p solidify-cli -- info model.stl       check a model from the command line'
Write-Host '  cargo build --release -p solidify-gui -p solidify-cli   optimised executables in target\release'
exit 0
