$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$workspace = Split-Path -Parent $project
$reverse = Join-Path $workspace 'reverse-engineering'

if (!(Test-Path -LiteralPath $reverse -PathType Container)) {
    Write-Host "跳过工作区布局检查：$workspace 不是包含 reverse-engineering 的整理后工作区。"
    exit 0
}

$forbidden = @('app', 'resources', 'src', 'qihang-legacy-reference', 'qihang206.exe', 'qihang-replica-arch')
foreach ($name in $forbidden) {
    if (Test-Path -LiteralPath (Join-Path $workspace $name)) {
        throw "工作区顶层不允许存在兼容入口或第二工作区：$name"
    }
}

if (Test-Path -LiteralPath (Join-Path $project 'legacy')) {
    throw '复刻仓库不允许保留 legacy/ 旧前端残留。'
}

$branches = @(git -C $project branch --format='%(refname:short)')
if ($LASTEXITCODE -ne 0) { throw '无法读取 Git 分支。' }
if ($branches.Count -ne 1 -or $branches[0] -ne 'main') {
    throw "只允许一个本地 main 分支，实际为：$($branches -join ', ')"
}

$worktrees = @(git -C $project worktree list --porcelain | Where-Object { $_ -like 'worktree *' })
if ($LASTEXITCODE -ne 0) { throw '无法读取 Git worktree。' }
if ($worktrees.Count -ne 1) {
    throw "只允许一个 Git worktree，实际为 $($worktrees.Count) 个。"
}

foreach ($name in @('app', 'resources', 'src', 'qihang-legacy-reference', 'qihang206.exe')) {
    if (!(Test-Path -LiteralPath (Join-Path $reverse $name))) {
        throw "逆向归档缺少条目：reverse-engineering/$name"
    }
}

Write-Host '工作区布局检查通过：单一 main 分支、单一 worktree、逆向资料独立归档。'
