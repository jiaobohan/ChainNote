# Runs the local quality gates used before packaging.
#
#   powershell -ExecutionPolicy Bypass -File scripts/check.ps1
#
# Each gate writes its full output to a temporary log. On success only a compact
# summary is printed; on failure the log is dumped and the script throws. The
# log indirection matters on Windows PowerShell 5.1: piping a native command's
# stderr (`2>&1`) turns every cargo progress line into an ErrorRecord, which the
# console renders as a red "NativeCommandError" block even when the build is
# fine.

$ErrorActionPreference = "Continue"
# Report non-ASCII paths (and captured logs) as UTF-8 instead of the OEM code page.
try { [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false) } catch { }

Set-Location (Split-Path -Parent $PSScriptRoot)

function Get-TestSummary {
    param([string[]]$Lines)

    $suites = 0
    $passed = 0
    $failed = 0
    $ignored = 0
    foreach ($line in $Lines) {
        if ($line -match '^test result: (?:ok|FAILED)\.\s+(\d+) passed;\s+(\d+) failed;\s+(\d+) ignored') {
            $suites++
            $passed += [int]$Matches[1]
            $failed += [int]$Matches[2]
            $ignored += [int]$Matches[3]
        }
    }
    if ($suites -eq 0) {
        return $null
    }
    $suiteWord = if ($suites -eq 1) { "suite" } else { "suites" }
    return "$suites $suiteWord, $passed passed, $failed failed, $ignored ignored"
}

function Invoke-Gate {
    param(
        [string]$Name,
        [string[]]$Arguments,
        [switch]$ReportTests
    )

    Write-Host "==> $Name"
    $logPath = [System.IO.Path]::GetTempFileName()
    $started = Get-Date
    try {
        # `*>` captures every stream, including the ErrorRecords PowerShell
        # 5.1 creates for native stderr, without printing them as failures.
        & cargo @Arguments *> $logPath
        $exitCode = $LASTEXITCODE
    } finally {
        $elapsed = [int]((Get-Date) - $started).TotalSeconds
    }

    if ($exitCode -ne 0) {
        Get-Content -LiteralPath $logPath | Out-Host
        Remove-Item -LiteralPath $logPath -Force -ErrorAction SilentlyContinue
        throw "Gate failed: $Name (exit code $exitCode)"
    }

    if ($ReportTests) {
        $summary = Get-TestSummary -Lines (Get-Content -LiteralPath $logPath)
        if ($summary) {
            Write-Host "    $summary"
        }
    }
    Remove-Item -LiteralPath $logPath -Force -ErrorAction SilentlyContinue
    Write-Host "    ok (${elapsed}s)"
}

Invoke-Gate "cargo fmt --all -- --check" @("fmt", "--all", "--", "--check")
Invoke-Gate "cargo clippy --all-targets --all-features -- -D warnings" @(
    "clippy", "--all-targets", "--all-features", "--", "-D", "warnings"
)
Invoke-Gate "cargo test --all-targets" @("test", "--all-targets") -ReportTests
Invoke-Gate "cargo build --release" @("build", "--release")
# Only the large-file test binary, so no suite reports "0 passed ... filtered out".
Invoke-Gate "cargo test --release --test large_file" @("test", "--release", "--test", "large_file") -ReportTests

# Packaging helpers are not compiled by cargo, so parse them explicitly. Mirrors
# the `bash -n` pass in scripts/check.sh.
Write-Host "==> PowerShell syntax check (scripts/*.ps1)"
foreach ($script in Get-ChildItem -Path $PSScriptRoot -Filter "*.ps1") {
    $tokens = $null
    $parseErrors = $null
    [System.Management.Automation.Language.Parser]::ParseFile(
        $script.FullName, [ref]$tokens, [ref]$parseErrors
    ) | Out-Null
    if ($parseErrors.Count -gt 0) {
        throw "syntax error in $($script.Name): $($parseErrors[0].Message)"
    }
}
Write-Host "    ok"

Write-Host "All quality gates passed."
