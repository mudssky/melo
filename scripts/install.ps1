#Requires -Version 5.1
<#
.SYNOPSIS
Melo Windows 幂等一键安装脚本（安装 melo.exe 与 melo-mcp.exe 并校验 SHA256SUMS.txt）。

.EXAMPLE
irm https://raw.githubusercontent.com/mudssky/melo/master/scripts/install.ps1 | iex
.\scripts\install.ps1 -Version v2.0.0 -Mirror https://gh-proxy.org/ -InstallDir "$env:LOCALAPPDATA\Programs\Melo"
#>
param(
    [string]$Version = "",
    [string]$Mirror = $env:MELO_MIRROR,
    [string]$InstallDir = $(if ($env:MELO_INSTALL_DIR) { $env:MELO_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\Melo" }),
    [string]$Repo = $(if ($env:MELO_REPO) { $env:MELO_REPO } else { "mudssky/melo" })
)

$ErrorActionPreference = "Stop"

function Resolve-WithMirror([string]$Url) {
    if ([string]::IsNullOrWhiteSpace($Mirror)) {
        return $Url
    }
    return "$($Mirror.TrimEnd('/'))/$Url"
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "melo-installer" }
    $Tag = $release.tag_name
} else {
    $Tag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
}
$CleanVer = $Tag.TrimStart("v")

$MeloExe = Join-Path $InstallDir "melo.exe"
if (Test-Path $MeloExe) {
    $currentOut = & $MeloExe --version 2>$null
    if ($currentOut -match "\b$([regex]::Escape($CleanVer))\b") {
        Write-Host "[melo-install] melo $CleanVer is already installed at $MeloExe (skipped)."
        exit 0
    }
}

$Archive = "melo-$Tag-windows-amd64.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"
$ArchiveUrl = Resolve-WithMirror "$BaseUrl/$Archive"
$SumsUrl = Resolve-WithMirror "$BaseUrl/SHA256SUMS.txt"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("melo-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir $Archive
    $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"

    Write-Host "[melo-install] Downloading $Archive ($Tag)..."
    Invoke-WebRequest -Uri $ArchiveUrl -OutFile $ArchivePath -UseBasicParsing
    Invoke-WebRequest -Uri $SumsUrl -OutFile $SumsPath -UseBasicParsing

    $ExpectedHash = $null
    foreach ($line in Get-Content $SumsPath) {
        if ($line -match "^([a-fA-F0-9]{64})\s+\*?$([regex]::Escape($Archive))$") {
            $ExpectedHash = $Matches[1].ToLowerInvariant()
            break
        }
    }
    if (-not $ExpectedHash) {
        throw "Missing checksum for $Archive in SHA256SUMS.txt"
    }

    $ActualHash = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $ExpectedHash) {
        throw "SHA-256 mismatch! expected=$ExpectedHash actual=$ActualHash"
    }

    $ExtractDir = Join-Path $TmpDir "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

    foreach ($binName in @("melo.exe", "melo-mcp.exe")) {
        $src = Join-Path $ExtractDir $binName
        if (Test-Path $src) {
            $dest = Join-Path $InstallDir $binName
            $backup = "$dest.old"
            if (Test-Path $backup) { Remove-Item $backup -Force -ErrorAction SilentlyContinue }
            if (Test-Path $dest) { Move-Item $dest $backup -Force }
            Move-Item $src $dest -Force
            if (Test-Path $backup) { Remove-Item $backup -Force -ErrorAction SilentlyContinue }
        }
    }

    Write-Host "[melo-install] Installed melo $CleanVer to $InstallDir"
    Write-Host "[melo-install] Ensure $InstallDir is in your user PATH, then restart any running melo daemon."
} finally {
    Remove-Item -Path $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
