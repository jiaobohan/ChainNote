$ErrorActionPreference = "Continue"

Set-Location (Split-Path -Parent $PSScriptRoot)

function Invoke-Gate {
    param(
        [string]$Name,
        [string[]]$Arguments
    )

    Write-Host "==> $Name"
    & cargo @Arguments 2>&1 | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "Gate failed: $Name (exit code $LASTEXITCODE)"
    }
}

Invoke-Gate "cargo fmt --all -- --check" @("fmt", "--all", "--", "--check")
Invoke-Gate "cargo clippy --all-targets --all-features -- -D warnings" @(
    "clippy", "--all-targets", "--all-features", "--", "-D", "warnings"
)
Invoke-Gate "cargo test --all-targets" @("test", "--all-targets")
Invoke-Gate "cargo build --release" @("build", "--release")
Invoke-Gate "cargo test --release large_file" @("test", "--release", "large_file")

Write-Host "All quality gates passed."
