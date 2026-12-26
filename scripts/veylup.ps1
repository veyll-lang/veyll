<#
.SYNOPSIS
    veylup — Official Veyll toolchain installer for Windows.
#>
$Version = if ($env:VEYLL_VERSION) { $env:VEYLL_VERSION } else { "latest" }
$Prefix = if ($env:VEYLL_PREFIX) { $env:VEYLL_PREFIX } else { "$env:USERPROFILE\.veyll" }

$ErrorActionPreference = "Stop"

$arch = if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64) {
    "aarch64"
} else {
    "x86_64"
}
$target = "$arch-pc-windows-msvc"

if ($Version -eq "latest") {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/veyll-lang/veyll/releases/latest" -Headers @{ "User-Agent" = "veylup" }
    $Version = $release.tag_name
}
$baseUrl = "https://github.com/veyll-lang/veyll/releases/download/$Version"
$archive = "veyll-$Version-$target.zip"

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("veylup-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

try {
    $archivePath = Join-Path $tmp $archive
    $sumsPath = Join-Path $tmp "SHA256SUMS"
    Write-Host "Downloading $baseUrl/$archive..."
    Invoke-WebRequest -Uri "$baseUrl/$archive" -OutFile $archivePath
    Invoke-WebRequest -Uri "$baseUrl/SHA256SUMS" -OutFile $sumsPath

    $actualHash = (Get-FileHash -Algorithm SHA256 -Path $archivePath).Hash.ToLowerInvariant()
    $expectedLine = Get-Content $sumsPath | Where-Object { $_ -match [regex]::Escape($archive) } | Select-Object -First 1
    if ($expectedLine) {
        $expectedHash = ($expectedLine -split "\s+")[0].ToLowerInvariant()
        if ($actualHash -ne $expectedHash) {
            throw "SHA-256 checksum mismatch for $archive"
        }
    }

    $binDir = Join-Path $Prefix "bin"
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    Expand-Archive -Path $archivePath -DestinationPath $tmp -Force

    $extracted = Get-ChildItem -Path $tmp -Directory | Select-Object -First 1
    Copy-Item (Join-Path $extracted.FullName "veyl.exe") (Join-Path $binDir "veyl.exe") -Force
    Copy-Item (Join-Path $extracted.FullName "veylc.exe") (Join-Path $binDir "veylc.exe") -Force
    if (Test-Path (Join-Path $extracted.FullName "std")) {
        $destStd = Join-Path $Prefix "std"
        if (Test-Path $destStd) { Remove-Item -Recurse -Force $destStd }
        Copy-Item (Join-Path $extracted.FullName "std") $destStd -Recurse -Force
    }

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($userPath -notlike "*$binDir*") {
        [Environment]::SetEnvironmentVariable("Path", "$userPath;$binDir", "User")
    }

    Write-Host "  ● Veyll installed to $binDir"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
