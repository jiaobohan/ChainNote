# Builds the Windows x64 portable package:
#
#   dist/ChainNote-<version>-win-x64/         unpacked portable folder
#   dist/ChainNote-<version>-win-x64.zip      redistributable archive
#   dist/SHA256SUMS.txt                       checksum of the archive
#
#   powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipChecks
#
# The binary is linked against the static MSVC CRT so the package runs on a
# clean Windows 10/11 machine without the Visual C++ redistributable. Icon and
# version metadata come from packaging/windows (see build.rs); the script fails
# when either is missing from the produced executable. The package also ships
# the user-facing documents listed in `packaging/docs.txt` (the manifest shared
# with the Linux packager and `tests/m9_package_docs.rs`) so README links work
# offline; developer docs stay in the repository. A failed
# run leaves no zip and no checksum behind, and the zip is content-checked
# before the checksum is written, so a partial folder can never sit next to an
# archive that still verifies.

[CmdletBinding()]
param(
    [string]$OutputDirectory = "dist",
    [switch]$SkipChecks
)

$ErrorActionPreference = "Stop"
# Report non-ASCII paths (and captured logs) as UTF-8 instead of the OEM code page.
try { [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false) } catch { }
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

# ZipArchive/ZipArchiveMode/CompressionLevel live in System.IO.Compression;
# loading it before the helper below is defined keeps the `[...]` type literals
# resolvable (`-AssemblyName System.IO.Compression.FileSystem` alone only loads the
# facade and does not expose those types).
Add-Type -AssemblyName System.IO.Compression

$target = "x86_64-pc-windows-msvc"
$metadata = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
$package = $metadata.packages | Where-Object { $_.name -eq "chainnote" } | Select-Object -First 1
if (-not $package) {
    throw "chainnote package not found in cargo metadata"
}
$version = $package.version
$packageName = "ChainNote-$version-win-x64"
$stageDir = Join-Path $repoRoot (Join-Path $OutputDirectory $packageName)
$zipPath = Join-Path $repoRoot (Join-Path $OutputDirectory "$packageName.zip")
$sumsPath = Join-Path $repoRoot (Join-Path $OutputDirectory "SHA256SUMS.txt")
$exePath = Join-Path $stageDir "chainnote.exe"

if (-not $SkipChecks) {
    & (Join-Path $PSScriptRoot "check.ps1")
}

Write-Host "==> Building $packageName (static CRT, $target)"
$previousRustFlags = $env:RUSTFLAGS
# Static CRT for portability, `/Brepro` for a reproducible PE (link.exe
# otherwise stamps the file with build time and host details, so rebuilding the
# same source produced a different executable and archive hash).
$env:RUSTFLAGS = "-C target-feature=+crt-static -C link-arg=/Brepro"
try {
    cargo build --release --target $target --bin chainnote
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed (exit code $LASTEXITCODE)"
    }
} finally {
    if ($null -eq $previousRustFlags) {
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    } else {
        $env:RUSTFLAGS = $previousRustFlags
    }
}

$builtExe = Join-Path $repoRoot "target/$target/release/chainnote.exe"
if (-not (Test-Path $builtExe)) {
    throw "expected binary not found: $builtExe"
}

# Fail loudly if the static CRT, icon or version metadata did not make it in.
$asciiProbe = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($builtExe))
foreach ($marker in @("VCRUNTIME140.dll", "api-ms-win-crt-")) {
    if ($asciiProbe.Contains($marker)) {
        throw "binary still imports $marker; static CRT build did not apply"
    }
}
$versionInfo = (Get-Item $builtExe).VersionInfo
if ($versionInfo.ProductVersion -ne $version) {
    throw "ProductVersion '$($versionInfo.ProductVersion)' != cargo version '$version' (icon/version resources missing?)"
}
Add-Type -AssemblyName System.Drawing
$icon = [System.Drawing.Icon]::ExtractAssociatedIcon($builtExe)
if ($null -eq $icon) {
    throw "executable has no icon resource"
}

# `Compress-Archive` in Windows PowerShell 5.1 stores entry names with `\`
# separators. That violates APPNOTE 4.4.17 (entries must use `/`), makes the
# content check below reject every entry, and turns the archive into a single
# oddly named file when a Linux `unzip` extracts it. Write the entries here
# instead: `/` separators, name-sorted order and pinned timestamps, so the
# archive verifies, extracts everywhere and stays reproducible.
function New-PortableArchive {
    param(
        [Parameter(Mandatory = $true)][string]$SourceDirectory,
        [Parameter(Mandatory = $true)][string]$DestinationPath,
        [Parameter(Mandatory = $true)][string]$RootName,
        [Parameter(Mandatory = $true)][DateTimeOffset]$EntryTime
    )
    if (Test-Path -LiteralPath $DestinationPath) {
        Remove-Item -LiteralPath $DestinationPath -Force
    }
    $root = $SourceDirectory.TrimEnd('\', '/')
    $stream = [System.IO.File]::Open($DestinationPath, [System.IO.FileMode]::CreateNew)
    try {
        $archive = [System.IO.Compression.ZipArchive]::new(
            $stream, [System.IO.Compression.ZipArchiveMode]::Create, $true)
        try {
            $paths = [string[]]@(Get-ChildItem -LiteralPath $root -Recurse -File | ForEach-Object { $_.FullName })
            # Ordinal order (not culture order) keeps the entry sequence stable on
            # every machine, which the reproducibility claim relies on.
            [Array]::Sort($paths, [StringComparer]::Ordinal)
            foreach ($path in $paths) {
                $relative = $path.Substring($root.Length).TrimStart('\', '/').Replace('\', '/')
                $entry = $archive.CreateEntry(
                    "$RootName/$relative", [System.IO.Compression.CompressionLevel]::Optimal)
                $entry.LastWriteTime = $EntryTime
                $source = [System.IO.File]::OpenRead($path)
                try {
                    $target = $entry.Open()
                    try {
                        $source.CopyTo($target)
                    } finally {
                        $target.Dispose()
                    }
                } finally {
                    $source.Dispose()
                }
            }
        } finally {
            $archive.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

# Archive timestamps follow HEAD's committer date so rebuilding the same commit
# keeps the same SHA-256. A dirty tree still uses HEAD because a published
# package must be rebuilt from the release commit; if Git is missing or the
# commit date cannot be read, fall back to the current time (the run is then no
# longer reproducible).
function Get-ArchiveTimestamp {
    try {
        if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
            throw "git was not found"
        }
        $commitIso = (& git log -1 --format=%cI 2>$null | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($commitIso)) {
            throw "git log failed (exit code $LASTEXITCODE)"
        }
        $commitTime = [DateTimeOffset]::Parse(
            $commitIso, [System.Globalization.CultureInfo]::InvariantCulture)
        # ZIP's DOS timestamp cannot represent dates outside 1980-2107.
        if ($commitTime.Year -lt 1980 -or $commitTime.Year -gt 2107) {
            throw "HEAD commit date '$commitIso' is outside the ZIP range 1980-2107"
        }
        $dirty = @(& git status --porcelain 2>$null)
        if ($LASTEXITCODE -ne 0) {
            throw "git status failed (exit code $LASTEXITCODE)"
        }
        if ($dirty.Count -gt 0) {
            Write-Warning "working tree has uncommitted changes; archive timestamps come from HEAD ($commitIso). Rebuild from the release commit before publishing."
        }
        # ZIP stores a local wall clock without a zone. Keep the offset recorded
        # in the commit instead of this machine's zone, and truncate to the DOS
        # 2-second resolution so ZIP and tar timestamps agree.
        $entryTime = $commitTime.AddTicks(-($commitTime.Ticks % [TimeSpan]::TicksPerSecond))
        $entryTime = $entryTime.AddSeconds(-($entryTime.Second % 2))
        return $entryTime
    } catch {
        $now = [DateTimeOffset]::Now
        $now = $now.AddTicks(-($now.Ticks % [TimeSpan]::TicksPerSecond))
        $now = $now.AddSeconds(-($now.Second % 2))
        Write-Warning "cannot read HEAD commit date ($($_.Exception.Message)); using the current time for archive timestamps"
        return $now
    }
}
$entryTime = Get-ArchiveTimestamp

Write-Host "==> Staging $stageDir"
# A running copy (including the one inside dist/) locks chainnote.exe and makes
# the staging delete fail with an obscure "access denied".
$running = @(Get-Process -Name "chainnote" -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    $paths = ($running | ForEach-Object { $_.Path } | Where-Object { $_ } | Sort-Object -Unique)
    $detail = if ($paths) { ":`n  " + ($paths -join "`n  ") } else { "" }
    throw "ChainNote is running$detail`nClose it (and any copy started from $stageDir) before packaging."
}
try {
    if (Test-Path $stageDir) {
        Remove-Item -Recurse -Force $stageDir
    }
    # Stale archives go away before staging, so an interrupted run cannot leave a
    # folder next to an older zip and checksum file that still verifies.
    foreach ($stale in @($zipPath, $sumsPath)) {
        if (Test-Path $stale) {
            Remove-Item -Force $stale
        }
    }
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    Copy-Item $builtExe (Join-Path $stageDir "chainnote.exe")
    # Ship exactly the user-facing documents listed in packaging/docs.txt, the
    # manifest shared with the Linux packager and tests/m9_package_docs.rs.
    # Developer docs (AGENTS.md, roadmap, ADRs, evidence, milestones) stay in the
    # repository on purpose.
    $docsManifest = Join-Path $repoRoot "packaging/docs.txt"
    if (-not (Test-Path $docsManifest)) {
        throw "missing documentation manifest: packaging/docs.txt"
    }
    $documents = @(Get-Content $docsManifest | ForEach-Object { $_.Trim() } |
        Where-Object { $_ -ne "" -and -not $_.StartsWith("#") })
    if ($documents.Count -eq 0) {
        throw "packaging/docs.txt lists no documents"
    }
    foreach ($document in $documents) {
        if ([System.IO.Path]::IsPathRooted($document) -or $document.Split('/') -contains "..") {
            throw "packaging/docs.txt: '$document' must stay inside the repository"
        }
        $source = Join-Path $repoRoot $document
        if (-not (Test-Path -LiteralPath $source)) {
            throw "missing packaged document: $document"
        }
        $destination = Join-Path $stageDir $document
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
        Copy-Item -LiteralPath $source -Destination $destination
    }

    # Normalise the staged text files (clone settings decide LF vs CRLF) and their
    # timestamps, so repeated runs of the same commit produce the same archive and
    # the same SHA-256. The files use the same wall clock as the ZIP entries.
    foreach ($document in $documents) {
        # Screenshots are binary: rewriting them would corrupt the PNG.
        if ($document.EndsWith(".png")) {
            continue
        }
        $path = Join-Path $stageDir $document
        $text = [System.IO.File]::ReadAllText($path)
        $text = $text.Replace("`r`n", "`n").Replace("`n", "`r`n")
        [System.IO.File]::WriteAllText($path, $text, [System.Text.UTF8Encoding]::new($false))
    }
    Get-ChildItem -LiteralPath $stageDir -Recurse -File | ForEach-Object {
        $_.LastWriteTime = $entryTime.DateTime
    }

    Write-Host "==> Compressing $zipPath"
    New-PortableArchive -SourceDirectory $stageDir -DestinationPath $zipPath `
        -RootName $packageName -EntryTime $entryTime

    # The folder used to be published without a content check, so a staging bug only
    # surfaced when a user opened the package.
    Write-Host "==> Verifying $zipPath"
    $required = @("$packageName/chainnote.exe")
    foreach ($document in $documents) {
        $required += "$packageName/$document"
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zipArchive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        $entries = @($zipArchive.Entries | ForEach-Object { $_.FullName })
    } finally {
        $zipArchive.Dispose()
    }
    # A `\`-separated entry is what broke this check before; reject it as an
    # archive defect instead of reporting every required entry as missing.
    $badSeparator = @($entries | Where-Object { $_.Contains('\') })
    if ($badSeparator.Count -gt 0) {
        throw "archive entries must use '/' separators: $($badSeparator[0])"
    }
    $missing = @($required | Where-Object { $entries -notcontains $_ })
    if ($missing.Count -gt 0) {
        throw "archive is missing: $($missing -join ', ')"
    }
    Write-Host "    $($required.Count) required entries present"

    # The archive must carry the manifest documents and nothing else from doc/:
    # a stale recursive copy or a newly added developer document would otherwise
    # ship silently.
    $expectedDocs = @($documents | Where-Object { $_.StartsWith("doc/") } |
        ForEach-Object { "$packageName/$_" })
    $actualDocs = @($entries | Where-Object {
        $_ -eq "$packageName/AGENTS.md" -or $_.StartsWith("$packageName/doc/")
    })
    $unexpectedDocs = @($actualDocs | Where-Object { $expectedDocs -notcontains $_ })
    if ($unexpectedDocs.Count -gt 0) {
        throw "unexpected documents in archive: $($unexpectedDocs -join ', ')"
    }
    Write-Host "    doc/ matches packaging/docs.txt ($($expectedDocs.Count) documents)"

    $hash = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = "$hash  $packageName.zip"
    [System.IO.File]::WriteAllText($sumsPath, "$line`n", [System.Text.UTF8Encoding]::new($false))
} catch {
    # A failed run must not publish a partial folder or an archive that does not
    # match it: leave dist/ without a zip or checksum instead.
    foreach ($path in @($zipPath, $sumsPath)) {
        if (Test-Path $path) {
            Remove-Item -Force $path -ErrorAction SilentlyContinue
        }
    }
    if (Test-Path $stageDir) {
        Remove-Item -Recurse -Force $stageDir -ErrorAction SilentlyContinue
    }
    throw
}

$size = [math]::Round((Get-Item $zipPath).Length / 1MB, 1)
Write-Host ""
Write-Host "Portable package ready:"
Write-Host "  folder : $stageDir"
Write-Host "  archive: $zipPath ($size MB)"
Write-Host "  sha256 : $hash"
Write-Host "  sums   : $sumsPath"
