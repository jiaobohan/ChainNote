# Version helper: `Cargo.toml` is the single source of truth.
#
#   powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 0.2.0
#   powershell -ExecutionPolicy Bypass -File scripts/bump-version.ps1 -Check
#
# `-Version` rewrites the package version, refreshes `Cargo.lock`, merges the
# `CHANGELOG.md` `## [Unreleased]` section into `## [<version>] - YYYY-MM-DD`,
# and prints the remaining release steps. `-Check` compares `Cargo.toml`,
# `Cargo.lock` and the newest released `CHANGELOG.md` heading, and exits non-zero
# when the lock file is stale or the changelog is behind.
#
# The version flows automatically into the executable's VERSIONINFO (see
# build.rs), the portable package directory/archive names, and the packaging
# script's `ProductVersion` assertion. Pre-release suffixes (`0.2.0-rc.1`) are
# allowed: VERSIONINFO keeps the suffix in the string fields and uses
# `0,2,0,0` for the numeric FILEVERSION.

[CmdletBinding(DefaultParameterSetName = "Bump")]
param(
    [Parameter(ParameterSetName = "Bump", Mandatory = $true, Position = 0)]
    [string]$Version,

    [Parameter(ParameterSetName = "Check", Mandatory = $true)]
    [switch]$Check
)

$ErrorActionPreference = "Stop"
try { [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false) } catch { }
Set-Location (Split-Path -Parent $PSScriptRoot)

$cargoToml = Join-Path (Get-Location) "Cargo.toml"
$cargoLock = Join-Path (Get-Location) "Cargo.lock"
$changelog = Join-Path (Get-Location) "CHANGELOG.md"

$versionPattern = '^\d+\.\d+\.\d+(-[0-9A-Za-z][0-9A-Za-z.-]*)?(\+[0-9A-Za-z.-]+)?$'

# Runs a native command with its output redirected to files. PowerShell 5.1
# turns a native command's stderr into ErrorRecords, which either render as red
# "NativeCommandError" blocks or terminate the script when
# $ErrorActionPreference is "Stop"; Start-Process sidesteps that entirely.
function Invoke-Native {
    param(
        [string]$FilePath,
        [string[]]$Arguments
    )

    $stdout = [System.IO.Path]::GetTempFileName()
    $stderr = [System.IO.Path]::GetTempFileName()
    try {
        $process = Start-Process -FilePath $FilePath -ArgumentList $Arguments `
            -Wait -PassThru -NoNewWindow `
            -RedirectStandardOutput $stdout -RedirectStandardError $stderr
        $lines = @()
        foreach ($path in @($stdout, $stderr)) {
            if (Test-Path $path) {
                $content = Get-Content -LiteralPath $path -Encoding UTF8 -ErrorAction SilentlyContinue
                if ($content) { $lines += $content }
            }
        }
        return [pscustomobject]@{ ExitCode = $process.ExitCode; Lines = $lines }
    } finally {
        Remove-Item -LiteralPath $stdout, $stderr -Force -ErrorAction SilentlyContinue
    }
}

function Get-ManifestVersion {
    $text = [System.IO.File]::ReadAllText($cargoToml)
    $match = [regex]::Match($text, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) {
        throw "cannot find the package version in Cargo.toml"
    }
    return $match.Groups[1].Value
}

function Get-LockVersion {
    if (-not (Test-Path $cargoLock)) {
        return $null
    }
    $text = [System.IO.File]::ReadAllText($cargoLock)
    $match = [regex]::Match(
        $text,
        '(?m)^name = "chainnote"\r?\nversion = "([^"]+)"')
    if (-not $match.Success) {
        return $null
    }
    return $match.Groups[1].Value
}

function Get-ChangelogVersions {
    $text = [System.IO.File]::ReadAllText($changelog)
    return [regex]::Matches($text, '(?m)^##\s+\[(\d+\.\d+\.\d+[^\]]*)\]') |
        ForEach-Object { $_.Groups[1].Value }
}

if ($Check) {
    $manifest = Get-ManifestVersion
    $lock = Get-LockVersion
    $documented = @(Get-ChangelogVersions)

    Write-Host ("Cargo.toml : {0}" -f $manifest)
    Write-Host ("Cargo.lock : {0}" -f $(if ($lock) { $lock } else { "<missing>" }))
    Write-Host ("CHANGELOG  : {0}" -f $(if ($documented.Count) { $documented -join ", " } else { "<no released section>" }))

    if ($lock -ne $manifest) {
        Write-Host "MISMATCH: Cargo.lock is stale; run this script with -Version $manifest or `cargo update --workspace`." -ForegroundColor Red
        exit 1
    }
    $newest = if ($documented.Count -gt 0) { $documented[0] } else { $null }
    if (-not $newest -or $newest -ne $manifest) {
        $shown = if ($newest) { $newest } else { "<none>" }
        Write-Host "MISMATCH: CHANGELOG.md newest released section is '$shown' but Cargo.toml declares '$manifest'; add '## [Unreleased]' release notes and run this script with -Version $manifest." -ForegroundColor Red
        exit 1
    }
    Write-Host "Version metadata is consistent."
    exit 0
}

if ($Version -notmatch $versionPattern) {
    throw "invalid version '$Version'; expected SemVer such as 0.2.0 or 0.2.0-rc.1"
}

$current = Get-ManifestVersion
$changelogText = [System.IO.File]::ReadAllText($changelog)
$documented = @(Get-ChangelogVersions)
$hasVersionHeading = $documented -contains $Version
$hasUnreleased = [regex]::IsMatch($changelogText, '(?m)^## \[Unreleased\][ \t]*(\r?\n|$)')
if (-not $hasVersionHeading -and -not $hasUnreleased) {
    throw "CHANGELOG.md has no '## [$Version]' section and no '## [Unreleased]' section; add release notes under '## [Unreleased]' before bumping."
}
$mergeChangelog = (-not $hasVersionHeading) -and $hasUnreleased
if ($current -eq $Version) {
    Write-Host "Cargo.toml already declares $Version; refreshing Cargo.lock only."
} else {
    Write-Host "Bumping $current -> $Version"
    $text = [System.IO.File]::ReadAllText($cargoToml)
    $updated = [regex]::Replace(
        $text,
        '(?m)^version\s*=\s*"[^"]+"',
        "version = `"$Version`"",
        1)
    [System.IO.File]::WriteAllText($cargoToml, $updated, [System.Text.UTF8Encoding]::new($false))
}

Write-Host "Refreshing Cargo.lock"
$update = Invoke-Native -FilePath "cargo" -Arguments @("update", "--workspace", "--offline")
if ($update.ExitCode -ne 0) {
    # A stale registry entry needs the network; retry without --offline.
    $update = Invoke-Native -FilePath "cargo" -Arguments @("update", "--workspace")
}
if ($update.ExitCode -ne 0) {
    $update.Lines | ForEach-Object { Write-Host $_ }
    throw "cargo update failed; Cargo.lock may still say $current"
}
$update.Lines |
    Where-Object { $_ -match 'Updating|Locking' } |
    ForEach-Object { Write-Host "    $_" }

$lock = Get-LockVersion
if ($lock -ne $Version) {
    throw "Cargo.lock still reports '$lock' instead of '$Version'"
}

if ($mergeChangelog) {
    $date = Get-Date -Format "yyyy-MM-dd"
    $dash = [char]0x2014
    $replacement = '## [' + $Version + '] ' + $dash + ' ' + $date + '$1'
    $updatedChangelog = [regex]::Replace(
        $changelogText,
        '(?m)^## \[Unreleased\][ \t]*(\r?\n|$)',
        $replacement,
        1)
    [System.IO.File]::WriteAllText(
        $changelog,
        $updatedChangelog,
        [System.Text.UTF8Encoding]::new($false))
    Write-Host "CHANGELOG.md: merged [Unreleased] into '## [$Version]' ($date)"
} elseif ($hasVersionHeading) {
    Write-Host "CHANGELOG.md already has '## [$Version]'"
}

Write-Host ""
Write-Host "Next steps:"
Write-Host "  1. Review CHANGELOG.md, commit the release commit and run the gates:  powershell -ExecutionPolicy Bypass -File scripts/check.ps1"
Write-Host "  2. Tag on Gitee (origin) and push:  git tag -a v$Version -m `"ChainNote $Version`" ; git push origin v$Version"
Write-Host "  3. Wait for the mirror sync; the release workflow runs both platform gates, builds the"
Write-Host "     portable packages, merges and verifies SHA256SUMS.txt, and publishes the release."
