# ==============================================================================
# @file packaging/windows/build-windows.ps1
# @brief Compatibility wrapper delegating to package_windows.ps1
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

param(
    [ValidateSet("Release", "Debug", "release", "debug")]
    [string]$Configuration = "Release"
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
& (Join-Path $ScriptDir "package_windows.ps1") -Configuration $Configuration
