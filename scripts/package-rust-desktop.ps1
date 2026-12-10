param(
    [Parameter(Mandatory)][string]$Executable,
    [string]$Destination,
    [string]$WebView2Loader,
    [string]$MakeNsis = 'makensis'
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$metadata = Get-Content -LiteralPath (Join-Path $project 'desktop.json') -Raw | ConvertFrom-Json
$Executable = (Resolve-Path -LiteralPath $Executable).Path
if (!$Destination) { $Destination = Join-Path $project "build/.qa/windows-amd64-rust-$($metadata.version)" }
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "目标目录已存在：$Destination" }

Add-Type -AssemblyName System.Reflection.Metadata
function Read-PeImports([string]$Path, [switch]$Library) {
    $stream = [IO.File]::OpenRead($Path)
    $image = $null
    try {
        $image = [System.Reflection.PortableExecutable.PEReader]::new($stream)
        $headers = $image.PEHeaders
        if ($headers.CoffHeader.Machine -ne 'Amd64' -or $headers.PEHeader.Magic -ne 'PE32Plus' -or $headers.IsDll -ne $Library.IsPresent) {
            throw "文件不是所需的 Windows x64 PE 文件：$Path"
        }
        $table = $headers.PEHeader.ImportTableDirectory
        if ($Library -or !$table.RelativeVirtualAddress) { return }
        $records = [byte[]]$image.GetSectionData($table.RelativeVirtualAddress).GetContent(0, $table.Size)
        for ($offset = 0; $offset + 20 -le $records.Length; $offset += 20) {
            $nameAddress = [BitConverter]::ToInt32($records, $offset + 12)
            if (!$nameAddress) { break }
            $section = $image.GetSectionData($nameAddress)
            $name = [byte[]]$section.GetContent(0, [Math]::Min(256, $section.Length))
            $length = [Array]::IndexOf($name, [byte]0)
            if ($length -le 0) { throw "无效的 Windows PE 导入名称：$Path" }
            [Text.Encoding]::ASCII.GetString($name, 0, $length)
        }
    } finally {
        if ($image) { $image.Dispose() }
        $stream.Dispose()
    }
}

$imports = @(Read-PeImports $Executable)
$externalRuntimes = @($imports | Where-Object { $_ -match '^(libgcc|libstdc\+\+|libwinpthread)' })
if ($externalRuntimes.Count) { throw "桌面程序仍依赖外部 MinGW 运行时：$($externalRuntimes -join ', ')" }
$loader = $null
if ($imports -contains 'WebView2Loader.dll') {
    $exeDirectory = Split-Path -Parent $Executable
    $loader = if ($WebView2Loader) { (Resolve-Path -LiteralPath $WebView2Loader).Path } else { Join-Path $exeDirectory 'WebView2Loader.dll' }
    if (!$WebView2Loader -and !(Test-Path -LiteralPath $loader -PathType Leaf)) {
        $candidates = @(Get-ChildItem -Path (Join-Path $exeDirectory 'build/webview2-com-sys-*/out/x64/WebView2Loader.dll') -File -ErrorAction SilentlyContinue |
            Get-FileHash -Algorithm SHA256 | Group-Object Hash)
        if ($candidates.Count -eq 1) { $loader = $candidates[0].Group[0].Path }
    }
    if (!(Test-Path -LiteralPath $loader -PathType Leaf)) { throw '找不到唯一的 x64 WebView2Loader.dll，请用 -WebView2Loader 指定 Cargo 构建生成的 DLL。' }
    Read-PeImports $loader -Library
}

$compiler = (Get-Command $MakeNsis -CommandType Application).Source
$exeName = "$($metadata.name).exe"
$installerName = "$($metadata.slug)-setup-$($metadata.version)-amd64.exe"
$displayName = $metadata.windows.displayName.Replace('$', '$$').Replace('"', '$\"')
$nsisArgs = @('-V2', "-DAPP_EXE=$exeName", "-DAPP_SETUP=$installerName", "-DAPP_NAME=$($metadata.name)",
    "-DAPP_VERSION=$($metadata.version)", "-DAPP_IDENTIFIER=$($metadata.identifier)",
    "-DAPP_INSTALL_DIR=$($metadata.windows.installDirName)", "-DAPP_DISPLAY_NAME=$displayName")
$parent = Split-Path -Parent $Destination
New-Item -ItemType Directory -Path $parent -Force | Out-Null
$stage = Join-Path $parent ('.rust-desktop-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    Copy-Item -LiteralPath $Executable -Destination (Join-Path $stage $exeName)
    $installedFiles = @($exeName)
    if ($loader) {
        Copy-Item -LiteralPath $loader -Destination (Join-Path $stage 'WebView2Loader.dll')
        $installedFiles = @('WebView2Loader.dll', $exeName)
        $nsisArgs += '-DAPP_LOADER'
    }
    [IO.File]::WriteAllText((Join-Path $stage '.mygo-files'), ($installedFiles -join "`n") + "`n")
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'windows/installer.nsi') -Destination $stage
    Push-Location -LiteralPath $stage
    try {
        & $compiler @nsisArgs installer.nsi
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $installerName -PathType Leaf)) {
            throw 'NSIS 未生成 Windows 安装程序。'
        }
    } finally {
        Pop-Location
    }
    Remove-Item -LiteralPath (Join-Path $stage '.mygo-files'), (Join-Path $stage 'installer.nsi') -Force
    [IO.Directory]::Move($stage, $Destination)
    Get-ChildItem -LiteralPath $Destination -File | Get-FileHash -Algorithm SHA256
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
