param(
    [int]$KeepRecent = 3,
    [string[]]$Protect = @('offline-windows-amd64-0.1.266'),
    [switch]$WhatIf
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$build = Join-Path $project 'build'
if (!(Test-Path -LiteralPath $build)) { throw "构建目录不存在：$build" }

$packages = Get-ChildItem -LiteralPath $build -Directory |
    Where-Object { $_.Name -match '^offline-windows-amd64-(\d+\.\d+\.\d+)$' } |
    Sort-Object { [version]$_.Name.Substring('offline-windows-amd64-'.Length) } -Descending

$keep = @('.qa', 'windows-amd64') + $Protect + ($packages | Select-Object -First $KeepRecent).Name
$targets = $packages | Where-Object { $_.Name -notin $keep }

$freed = 0
foreach ($target in $targets) {
    $size = (Get-ChildItem -LiteralPath $target.FullName -Recurse -File -ErrorAction SilentlyContinue |
        Measure-Object Length -Sum).Sum
    $freed += $size
    if ($WhatIf) {
        Write-Host "将删除 $($target.Name) ($([math]::Round($size / 1MB, 1)) MB)"
    } else {
        Remove-Item -LiteralPath $target.FullName -Recurse -Force
        Write-Host "已删除 $($target.Name)"
    }
}

$verb = if ($WhatIf) { '将释放' } else { '已释放' }
Write-Host "$verb $([math]::Round($freed / 1GB, 2)) GB，保留 $($keep -join ', ')。"
