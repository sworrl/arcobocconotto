<#
.SYNOPSIS
  One-line Windows installer and updater for arcobocconotto (Rust v3).
  Usage: irm https://raw.githubusercontent.com/sworrl/arcobocconotto/main/install.ps1 | iex
#>
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [string]$InstallDir = "",
    [switch]$NoStart,
    [switch]$Portable,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$RepoSlug = "sworrl/arcobocconotto"
$DefaultDir = Join-Path $env:LOCALAPPDATA "Arcobocconotto"
$Headers = @{ "User-Agent" = "arcobocconotto-installer" }

function Get-ExpectedSha256 {
    param(
        [string]$SumsPath,
        [string]$FileName
    )
    if (-not (Test-Path $SumsPath)) { return $null }
    foreach ($line in Get-Content -Path $SumsPath) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
            if ($Matches[2] -eq $FileName) {
                return $Matches[1].ToLowerInvariant()
            }
        }
    }
    return $null
}

function Remove-ArcoInstallation {
    param([string]$TargetDir)
    foreach ($proc in @("rgb-tray", "arcobocconotto", "redragon-bridge")) {
        Get-Process -Name $proc -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Seconds 1
    if (Test-Path $TargetDir) {
        Remove-Item -Path $TargetDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "ArcobocconottoRGB" -ErrorAction SilentlyContinue
    $programs = [Environment]::GetFolderPath("Programs")
    if (Test-Path $programs) {
        Remove-Item -Path (Join-Path $programs "Arcobocconotto RGB Tray.lnk") -Force -ErrorAction SilentlyContinue
        Remove-Item -Path (Join-Path $programs "Arcobocconotto RGB Controller.lnk") -Force -ErrorAction SilentlyContinue
    }
    Write-Host "Removed arcobocconotto from $TargetDir"
}

if ($Uninstall) {
    $target = if ([string]::IsNullOrWhiteSpace($InstallDir)) { $DefaultDir } else { $InstallDir }
    Remove-ArcoInstallation -TargetDir $target
    return
}

$Tag = $null
$BaseDownload = $null
if ($Version -eq "latest") {
    try {
        $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$RepoSlug/releases/latest" -Headers $Headers -UseBasicParsing
        $Tag = $rel.tag_name
        $BaseDownload = "https://github.com/$RepoSlug/releases/download/$Tag"
    } catch {
        $Tag = "latest"
        $BaseDownload = "https://github.com/$RepoSlug/releases/latest/download"
    }
} else {
    $Tag = $Version
    $BaseDownload = "https://github.com/$RepoSlug/releases/download/$Tag"
}

$AssetName = if ($Portable) { "arcobocconotto-win64-portable.zip" } else { "arcobocconotto-setup.exe" }
$TempDir = Join-Path $env:TEMP ("arcobocconotto-install-" + $PID)
New-Item -ItemType Directory -Path $TempDir -Force | Out-Null

try {
    Write-Host "arcobocconotto installer ($Tag)"
    $AssetPath = Join-Path $TempDir $AssetName
    $SumsPath = Join-Path $TempDir "SHA256SUMS.txt"

    Write-Host "Downloading $AssetName..."
    Invoke-WebRequest -Uri "$BaseDownload/$AssetName" -OutFile $AssetPath -Headers $Headers -UseBasicParsing

    try {
        Invoke-WebRequest -Uri "$BaseDownload/SHA256SUMS.txt" -OutFile $SumsPath -Headers $Headers -UseBasicParsing
    } catch {
        Write-Warning "SHA256SUMS.txt could not be downloaded; skipping checksum check."
    }

    $Expected = Get-ExpectedSha256 -SumsPath $SumsPath -FileName $AssetName
    if ($Expected) {
        $Actual = (Get-FileHash -Path $AssetPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($Actual -ne $Expected) {
            throw "SHA-256 mismatch for $AssetName (expected $Expected, got $Actual)"
        }
        Write-Host "SHA-256 verified ($($Actual.Substring(0, 12))...)"
    }

    Unblock-File -Path $AssetPath -ErrorAction SilentlyContinue

    if ($Portable) {
        $Dest = if ([string]::IsNullOrWhiteSpace($InstallDir)) { Join-Path (Get-Location).Path "arcobocconotto-portable" } else { $InstallDir }
        New-Item -ItemType Directory -Path $Dest -Force | Out-Null
        Expand-Archive -Path $AssetPath -DestinationPath $Dest -Force
        Write-Host "Extracted portable bundle to $Dest"
    } else {
        $SetupArgs = @("install", "--quiet")
        if (-not [string]::IsNullOrWhiteSpace($InstallDir)) {
            $SetupArgs += @("--dir", $InstallDir)
        }
        if ($NoStart) {
            $SetupArgs += "--no-start"
        }
        & $AssetPath @SetupArgs
        if ($LASTEXITCODE -ne 0) {
            throw "arcobocconotto-setup.exe exited with code $LASTEXITCODE"
        }
        $FinalDir = if ([string]::IsNullOrWhiteSpace($InstallDir)) { $DefaultDir } else { $InstallDir }
        Write-Host "Installed to $FinalDir"
        if (-not $NoStart) {
            Write-Host "WebUI: http://127.0.0.1:8000/"
        }
    }
} finally {
    Remove-Item -Path $TempDir -Recurse -Force -ErrorAction SilentlyContinue
}
