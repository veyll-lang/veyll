$ErrorActionPreference = "Stop"
# veylup - Official Veyll + Trace toolchain installer and upgrader for Windows.

$Version = if ($env:VEYLL_VERSION) { $env:VEYLL_VERSION } else { "latest" }
$TraceVersion = if ($env:VEYLL_TRACE_VERSION) { $env:VEYLL_TRACE_VERSION } else { "latest" }
$LoomVersion = if ($env:VEYLL_LOOM_VERSION) { $env:VEYLL_LOOM_VERSION } else { "latest" }
$NoTrace = ($env:VEYLL_NO_TRACE -eq "1" -or $env:VEYLL_NO_TRACE -eq "true")
$NoLoom = ($env:VEYLL_NO_LOOM -eq "1" -or $env:VEYLL_NO_LOOM -eq "true")
$WithLoom = ($env:VEYLL_WITH_LOOM -eq "1" -or $env:VEYLL_WITH_LOOM -eq "true")
$Force = ($env:VEYLL_FORCE -eq "1" -or $env:VEYLL_FORCE -eq "true")
$Prefix = if ($env:VEYLL_PREFIX) { $env:VEYLL_PREFIX } else { "$env:USERPROFILE\.veyll" }

$arch = if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64) {
    "aarch64"
} else {
    "x86_64"
}
$target = "$arch-pc-windows-msvc"
$binDir = Join-Path $Prefix "bin"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null
Get-ChildItem -Path $binDir -Filter "*.old*" -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue

function Install-VeyllBinary {
    param([string]$SourcePath, [string]$DestPath)
    $oldPath = $null
    if (Test-Path $DestPath) {
        $suffix = [System.Guid]::NewGuid().ToString("N").Substring(0, 8)
        $oldPath = "$DestPath.old.$suffix"
        Move-Item -Path $DestPath -Destination $oldPath -Force
    }
    Copy-Item -Path $SourcePath -Destination $DestPath -Force
    if ($oldPath) {
        Remove-Item $oldPath -Force -ErrorAction SilentlyContinue
    }
}

if ($Version -eq "latest") {
    $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/veyll-lang/veyll/releases/latest" -Headers @{ "User-Agent" = "veylup" }
    $Version = $rel.tag_name
}
if (-not $NoTrace -and $TraceVersion -eq "latest") {
    try {
        $trel = Invoke-RestMethod -Uri "https://api.github.com/repos/veyll-lang/trace/releases/latest" -Headers @{ "User-Agent" = "veylup" }
        $TraceVersion = $trel.tag_name
    } catch {
        Write-Host "  ! Could not resolve veyll-lang/trace latest release; skipping trace."
        $NoTrace = $true
    }
}

if (-not $NoLoom -and -not $WithLoom) {
    if ([Environment]::UserInteractive) {
        try {
            $ans = Read-Host "  ? Install Veyll Loom package manager (loom, loom-server)? [Y/n]"
            if ($ans -match "^[nN]") {
                $NoLoom = $true
            } else {
                $WithLoom = $true
            }
        } catch {
            $NoLoom = $true
        }
    } else {
        $NoLoom = $true
    }
}

if ($WithLoom -and -not $NoLoom -and $LoomVersion -eq "latest") {
    try {
        $lrel = Invoke-RestMethod -Uri "https://api.github.com/repos/veyll-lang/loom/releases/latest" -Headers @{ "User-Agent" = "veylup" }
        $LoomVersion = $lrel.tag_name
    } catch {
        Write-Host "  ! Could not resolve veyll-lang/loom latest release; skipping loom."
        $NoLoom = $true
        $WithLoom = $false
    }
}

$installedVeyl = $null
$veylExe = Join-Path $binDir "veyl.exe"
if (Test-Path $veylExe) {
    try {
        $rawVer = (& $veylExe --version 2>$null)
        if ($rawVer -match "([0-9]+\.[0-9]+\.[0-9]+[^\s]*)") { $installedVeyl = "v" + $Matches[1] }
    } catch {}
}

$installedTrace = $null
$traceExe = Join-Path $binDir "veyl-trace.exe"
if (Test-Path $traceExe) {
    try {
        $rawTVer = (& $traceExe --version 2>$null)
        if ($rawTVer -match "([0-9]+\.[0-9]+\.[0-9]+[^\s]*)") { $installedTrace = "v" + $Matches[1] }
    } catch {}
}

$installedLoom = $null
$loomExe = Join-Path $binDir "loom.exe"
if (Test-Path $loomExe) {
    try {
        $rawLVer = (& $loomExe --version 2>$null)
        if ($rawLVer -match "([0-9]+\.[0-9]+\.[0-9]+[^\s]*)") { $installedLoom = "v" + $Matches[1] }
    } catch {}
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("veylup-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

try {
    # 1. Install or upgrade Veyll core (veyl, veylc, std/)
    if (-not $Force -and $installedVeyl -eq $Version -and (Test-Path (Join-Path $binDir "veylc.exe"))) {
        Write-Host "  ● veyl $Version is already up to date"
    } else {
        if ($installedVeyl) {
            Write-Host "  ▲ Upgrading veyl $installedVeyl -> $Version..."
        } else {
            Write-Host "  ▲ Installing veyl $Version ($target)..."
        }
        $baseUrl = "https://github.com/veyll-lang/veyll/releases/download/$Version"
        $archive = "veyll-$Version-$target.zip"
        $archivePath = Join-Path $tmp $archive
        $sumsPath = Join-Path $tmp "SHA256SUMS.veyll"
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

        $veyllOut = Join-Path $tmp "veyll-extract"
        Expand-Archive -Path $archivePath -DestinationPath $veyllOut -Force
        $extracted = Get-ChildItem -Path $veyllOut -Directory | Select-Object -First 1
        $srcRoot = if ($extracted) { $extracted.FullName } else { $veyllOut }
        Install-VeyllBinary (Join-Path $srcRoot "veyl.exe") (Join-Path $binDir "veyl.exe")
        Install-VeyllBinary (Join-Path $srcRoot "veylc.exe") (Join-Path $binDir "veylc.exe")
        if (Test-Path (Join-Path $srcRoot "std")) {
            $destStd = Join-Path $Prefix "std"
            if (Test-Path $destStd) { Remove-Item -Recurse -Force $destStd }
            Copy-Item (Join-Path $srcRoot "std") $destStd -Recurse -Force
        }
    }

    # 2. Install or upgrade Trace (veyl-trace, veyl-trace-dap)
    if (-not $NoTrace) {
        if (-not $Force -and $installedTrace -eq $TraceVersion) {
            Write-Host "  ● veyl-trace $TraceVersion is already up to date"
        } else {
            if ($installedTrace) {
                Write-Host "  ▲ Upgrading veyl-trace $installedTrace -> $TraceVersion..."
            } else {
                Write-Host "  ▲ Installing veyl-trace $TraceVersion ($target)..."
            }
            $tBaseUrl = "https://github.com/veyll-lang/trace/releases/download/$TraceVersion"
            $tArchive = "veyl-trace-$TraceVersion-$target.zip"
            $tArchivePath = Join-Path $tmp $tArchive
            $tSumsPath = Join-Path $tmp "SHA256SUMS.trace"
            Invoke-WebRequest -Uri "$tBaseUrl/$tArchive" -OutFile $tArchivePath
            Invoke-WebRequest -Uri "$tBaseUrl/SHA256SUMS" -OutFile $tSumsPath

            $tActualHash = (Get-FileHash -Algorithm SHA256 -Path $tArchivePath).Hash.ToLowerInvariant()
            $tExpectedLine = Get-Content $tSumsPath | Where-Object { $_ -match [regex]::Escape($tArchive) } | Select-Object -First 1
            if ($tExpectedLine) {
                $tExpectedHash = ($tExpectedLine -split "\s+")[0].ToLowerInvariant()
                if ($tActualHash -ne $tExpectedHash) {
                    throw "SHA-256 checksum mismatch for $tArchive"
                }
            }

            $traceOut = Join-Path $tmp "trace-extract"
            Expand-Archive -Path $tArchivePath -DestinationPath $traceOut -Force
            Get-ChildItem -Path $traceOut -Recurse -File -Filter "veyl-trace*.exe" | ForEach-Object {
                Install-VeyllBinary $_.FullName (Join-Path $binDir $_.Name)
            }
        }
    }

    # 3. Install or upgrade Loom (loom, loom-server) when selected
    if ($WithLoom -and -not $NoLoom) {
        if (-not $Force -and $installedLoom -eq $LoomVersion -and (Test-Path (Join-Path $binDir "loom-server.exe"))) {
            Write-Host "  ● loom $LoomVersion is already up to date"
        } else {
            if ($installedLoom) {
                Write-Host "  ▲ Upgrading loom $installedLoom -> $LoomVersion..."
            } else {
                Write-Host "  ▲ Installing loom $LoomVersion ($target)..."
            }
            $lBaseUrl = "https://github.com/veyll-lang/loom/releases/download/$LoomVersion"
            $lArchive = "loom-$LoomVersion-$target.zip"
            $lArchivePath = Join-Path $tmp $lArchive
            $lSumsPath = Join-Path $tmp "SHA256SUMS.loom"
            Invoke-WebRequest -Uri "$lBaseUrl/$lArchive" -OutFile $lArchivePath
            Invoke-WebRequest -Uri "$lBaseUrl/SHA256SUMS" -OutFile $lSumsPath

            $lActualHash = (Get-FileHash -Algorithm SHA256 -Path $lArchivePath).Hash.ToLowerInvariant()
            $lExpectedLine = Get-Content $lSumsPath | Where-Object { $_ -match [regex]::Escape($lArchive) } | Select-Object -First 1
            if ($lExpectedLine) {
                $lExpectedHash = ($lExpectedLine -split "\s+")[0].ToLowerInvariant()
                if ($lActualHash -ne $lExpectedHash) {
                    throw "SHA-256 checksum mismatch for $lArchive"
                }
            }

            $loomOut = Join-Path $tmp "loom-extract"
            Expand-Archive -Path $lArchivePath -DestinationPath $loomOut -Force
            Install-VeyllBinary (Join-Path $loomOut "loom-$LoomVersion-$target\loom.exe") (Join-Path $binDir "loom.exe")
            Install-VeyllBinary (Join-Path $loomOut "loom-$LoomVersion-$target\loom-server.exe") (Join-Path $binDir "loom-server.exe")
        }
    }

    # 4. Ensure User PATH includes $binDir
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($userPath -notlike "*$binDir*") {
        [Environment]::SetEnvironmentVariable("Path", "$userPath;$binDir", "User")
    }

    # 5. Write toolchain metadata & run post-install verification
    $meta = @{
        target = $target
        veyl = $Version
        trace = if ($NoTrace) { $null } else { $TraceVersion }
        loom = if ($WithLoom -and -not $NoLoom) { $LoomVersion } else { $null }
        installed_at = (Get-Date).ToUniversalTime().ToString("o")
    } | ConvertTo-Json
    Set-Content -Path (Join-Path $Prefix "toolchain.json") -Value $meta -Encoding UTF8

    $updCache = @{
        latest_veyl = $Version
        latest_trace = if ($NoTrace) { $null } else { $TraceVersion }
        latest_loom = if ($WithLoom -and -not $NoLoom) { $LoomVersion } else { $null }
    } | ConvertTo-Json
    Set-Content -Path (Join-Path $Prefix "update-check.json") -Value $updCache -Encoding UTF8

    $vCheck = (& (Join-Path $binDir "veyl.exe") --version)
    $cCheck = (& (Join-Path $binDir "veylc.exe") --version)
    Write-Host ""
    Write-Host "  ● Verified $vCheck"
    Write-Host "  ● Verified $cCheck"
    if (-not $NoTrace -and (Test-Path (Join-Path $binDir "veyl-trace.exe"))) {
        $tCheck = (& (Join-Path $binDir "veyl-trace.exe") --version)
        Write-Host "  ● Verified $tCheck"
    }
    if ($WithLoom -and -not $NoLoom -and (Test-Path (Join-Path $binDir "loom.exe"))) {
        $lCheck = (& (Join-Path $binDir "loom.exe") --version)
        Write-Host "  ● Verified $lCheck"
    }
    Write-Host "  Toolchain installed to $binDir"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
