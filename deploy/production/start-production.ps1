$ErrorActionPreference = 'Stop'
$desktop = Join-Path $PSScriptRoot 'ZhisuanLocal.exe'
if (!(Test-Path -LiteralPath $desktop -PathType Leaf)) { throw '请先解压完整的发布包。' }
Start-Process -FilePath $desktop -WorkingDirectory $PSScriptRoot
