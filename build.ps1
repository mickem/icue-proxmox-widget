<#
.SYNOPSIS
    Builds the pvestatus daemon and packages the iCUE widget into dist\.

.PARAMETER SkipDaemon
    Only package the widget.

.PARAMETER SkipWidget
    Only build the daemon.
#>
param(
    [switch]$SkipDaemon,
    [switch]$SkipWidget
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null

if (-not $SkipDaemon) {
    Write-Host '==> Building daemon (cargo build --release)' -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $root 'daemon\Cargo.toml')
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    foreach ($exe in 'pvestatus.exe', 'pvestatusd.exe') {
        Copy-Item (Join-Path $root "daemon\target\release\$exe") $dist -Force
    }
}

if (-not $SkipWidget) {
    Write-Host '==> Validating and packaging widget (icuewidget-cli)' -ForegroundColor Cyan
    $widget = Join-Path $root 'widget'
    # Uses a global `icuewidget` if installed (npm i -g icuewidget-cli), otherwise npx.
    # Call the .cmd shims, not npm's .ps1 ones: npx.ps1 re-parses the *source text* of the
    # calling line and re-runs it in its own scope, so splatted @args arrive empty.
    function Invoke-WidgetCli {
        if (Get-Command icuewidget.cmd -ErrorAction SilentlyContinue) { & icuewidget.cmd @args }
        else { & npx.cmd --yes icuewidget-cli @args }
        if ($LASTEXITCODE) { throw "icuewidget $($args[0]) failed (exit $LASTEXITCODE)" }
    }
    $manifest = Get-Content (Join-Path $widget 'manifest.json') -Raw | ConvertFrom-Json
    $out = Join-Path $dist ("proxmox-dashboard-{0}.icuewidget" -f $manifest.version)
    Invoke-WidgetCli validate $widget
    Invoke-WidgetCli package $widget -o $out
}

Write-Host "==> Done. Output in $dist" -ForegroundColor Green
Get-ChildItem $dist | Format-Table Name, Length, LastWriteTime -AutoSize
