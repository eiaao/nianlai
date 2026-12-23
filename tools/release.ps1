#Requires -Version 5.1
<#
.SYNOPSIS
  构建并打包拈来 Windows x64 便携版，不制作安装包或签名。
.DESCRIPTION
  版本以 src-tauri/Cargo.toml 为准；Tauri 配置省略 version，package.json 自动同步。
  先拒绝未提交改动，再安装依赖、按需构建，生成 ZIP、SHA-256 和构建信息。
  目标目录通过 Cargo 元数据读取，遵守 CARGO_TARGET_DIR 和 Cargo 的目录配置。
.PARAMETER Version
  可选的 SemVer 版本，例如 0.1.0-alpha.1；不传则使用 Cargo.toml 的版本。
  指定新版本会修改版本清单和 Cargo.lock，请在发布后审查并提交这些改动。
.PARAMETER SkipBuild
  跳过正式版构建，直接打包已有程序；仍同步版本并安装前端依赖。
  程序必须位于 Cargo 目标目录的 x86_64-pc-windows-msvc/release 子目录中。
  不核验已有程序的内嵌版本；构建信息明确记录跳过构建和程序文件时间。
.PARAMETER OutDir
  输出目录，默认是仓库根目录的 release；相对路径始终相对于仓库根目录。
  不得指向前端资源目录及其子目录，或仓库根目录、src、src-tauri。
.PARAMETER AllowDirty
  允许工作区有未提交改动；构建信息会记录最终是否存在未提交改动。
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\release.ps1
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\release.ps1 -SkipBuild -OutDir release\自测
#>
[CmdletBinding()]
param(
    [string]$Version,
    [switch]$SkipBuild,
    [ValidateNotNullOrEmpty()][string]$OutDir = 'release',
    [switch]$AllowDirty
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$script:ReleaseTarget = 'x86_64-pc-windows-msvc'
# 使用说明中的产品默认值集中在此处，方便与设置和托盘行为同步。
$script:UsageDefaults = @{
    Hotkey = 'Ctrl+`（反引号键）'
    HotkeyEnglish = 'Ctrl+` (the backtick key)'
    SettingsFile = '%APPDATA%\Nianlai\settings.json'
    DataDirectory = '%LOCALAPPDATA%\Nianlai\data'
    LogDirectory = '%LOCALAPPDATA%\Nianlai\logs'
    Exit = '托盘图标右键“退出”，或 Ctrl+Alt+Shift+Q。'
    Instance = '只运行一个实例，再次双击会呼出已在运行的面板。'
    AutoStart = '开机自启：在托盘菜单里勾选。'
}
$script:Utf8Bom = New-Object System.Text.UTF8Encoding($true)
$script:Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
try { [Console]::OutputEncoding = $script:Utf8NoBom } catch { }

function Write-ReleaseText([string]$Path, [string]$Content) {
    $text = $Content -replace '\r?\n', "`r`n"
    [IO.File]::WriteAllText($Path, $text, $script:Utf8Bom)
}

function Set-ManifestText([string]$Path, [string]$Content) {
    if ([IO.File]::ReadAllText($Path) -cne $Content) {
        [IO.File]::WriteAllText($Path, $Content, $script:Utf8NoBom)
    }
}

function Assert-Command([string]$Name) {
    if ($LASTEXITCODE -ne 0) {
        throw ("{0}失败，退出码 {1}；已停止发布。" -f $Name, $LASTEXITCODE)
    }
}

# Windows PowerShell 5 下 Get-FileHash 可能不可用，直接用 .NET 计算小写十六进制 SHA-256。
function Get-Sha256([string]$Path) {
    $sha = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($Path)
    try {
        return ([BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

function Resolve-ReleasePath([string]$Path, [string]$BasePath) {
    if ([IO.Path]::IsPathRooted($Path)) {
        return [IO.Path]::GetFullPath($Path)
    }
    return [IO.Path]::GetFullPath((Join-Path $BasePath $Path))
}

function Assert-PortableExecutable([string]$Path) {
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) {
            throw 'PE 程序头损坏，不能打包 Windows x64 便携版。'
        }
        $stream.Position = 60
        $peOffset = $reader.ReadUInt32()
        if ([uint64]$peOffset + 6 -gt $stream.Length) {
            throw 'PE 程序头偏移超出文件范围。'
        }
        $stream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'PE 程序必须是 Windows x64（AMD64），不能使用其他架构。'
        }
    } finally {
        $reader.Dispose()
    }
}

$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..')).TrimEnd('\', '/')
$staging = $null
Push-Location -LiteralPath $repoRoot
try {
    # 必须先校验目录，再同步版本、安装依赖或构建，避免危险参数产生任何文件改动。
    $configPath = Join-Path $repoRoot 'src-tauri\tauri.conf.json'
    $config = [IO.File]::ReadAllText($configPath) | ConvertFrom-Json
    if (-not $config.PSObject.Properties['build'] -or $null -eq $config.build -or
        -not $config.build.PSObject.Properties['frontendDist'] -or
        $config.build.frontendDist -isnot [string] -or [string]::IsNullOrWhiteSpace($config.build.frontendDist)) {
        throw 'tauri.conf.json 的 build.frontendDist 必须指定前端资源目录。'
    }
    $outputPath = Resolve-ReleasePath $OutDir $repoRoot
    $normalizedOutput = $outputPath.TrimEnd('\', '/')
    $frontendPath = (Resolve-ReleasePath $config.build.frontendDist (Split-Path -Parent $configPath)).TrimEnd('\', '/')
    $frontendPrefix = $frontendPath + [IO.Path]::DirectorySeparatorChar
    if ([string]::Equals($normalizedOutput, $frontendPath, [StringComparison]::OrdinalIgnoreCase) -or
        $normalizedOutput.StartsWith($frontendPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw '输出目录不能等于前端资源目录（frontendDist），也不能位于其内部。'
    }
    foreach ($protectedPath in @($repoRoot, (Join-Path $repoRoot 'src'), (Join-Path $repoRoot 'src-tauri'))) {
        if ([string]::Equals($normalizedOutput, $protectedPath, [StringComparison]::OrdinalIgnoreCase)) {
            throw '输出目录不能是仓库根目录、src 或 src-tauri。'
        }
    }

    $gitRoot = & git rev-parse --show-toplevel
    Assert-Command '读取 Git 工作区'
    if ([IO.Path]::GetFullPath($gitRoot).TrimEnd('\', '/') -ne $repoRoot) {
        throw '脚本必须位于当前 Git 工作区的 tools 目录中。'
    }
    $gitStatus = @(& git status --porcelain=v1 --untracked-files=all)
    Assert-Command '检查 Git 状态'
    if ($gitStatus.Count -gt 0 -and -not $AllowDirty) {
        throw '工作区有未提交改动，请先提交；确需带改动打包时使用 -AllowDirty。'
    }
    $gitCommit = & git rev-parse HEAD
    Assert-Command '读取 Git 提交'

    $cargoPath = Join-Path $repoRoot 'src-tauri\Cargo.toml'
    $packagePath = Join-Path $repoRoot 'package.json'
    $cargoText = [IO.File]::ReadAllText($cargoPath)
    $packageSection = [regex]::Match($cargoText, '(?ms)^\[package\][ \t]*\r?\n(?<body>.*?)(?=^\[|\z)')
    $cargoVersion = [regex]::Match($packageSection.Groups['body'].Value, '(?m)^version[ \t]*=[ \t]*"(?<version>[^"\r\n]+)"')
    if (-not $packageSection.Success -or -not $cargoVersion.Success) {
        throw '无法读取 src-tauri/Cargo.toml 的应用版本。'
    }
    if (-not $PSBoundParameters.ContainsKey('Version')) {
        $Version = $cargoVersion.Groups['version'].Value
    }
    # 数字预发布标识不能有前导零；构建元数据允许数字和连字符。
    $number = '(0|[1-9][0-9]*)'
    $pre = '(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)'
    $semver = '\A' + $number + '\.' + $number + '\.' + $number + '(-' + $pre + '(\.' + $pre + ')*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?\z'
    if ([string]::IsNullOrEmpty($Version) -or $Version -cnotmatch $semver) {
        throw '版本号必须是有效的 SemVer，例如 0.1.0-alpha.1。'
    }
    $packageText = [IO.File]::ReadAllText($packagePath)
    $packageVersion = [regex]::Matches($packageText, '"version"\s*:\s*"(?<version>[^"\r\n]*)"')
    if ($packageVersion.Count -ne 1 -or -not ($packageText | ConvertFrom-Json).version) {
        throw 'package.json 必须包含唯一的应用 version 字段。'
    }
    if ($config.PSObject.Properties.Name -contains 'version') {
        throw '请移除 tauri.conf.json 的 version 字段，让 Tauri 使用 Cargo.toml 的版本。'
    }

    Write-Host ("发布版本：{0}" -f $Version)
    $versionGroup = $cargoVersion.Groups['version']
    $versionOffset = $packageSection.Groups['body'].Index + $versionGroup.Index
    $cargoText = $cargoText.Remove($versionOffset, $versionGroup.Length).Insert($versionOffset, $Version)
    $versionGroup = $packageVersion[0].Groups['version']
    $packageText = $packageText.Remove($versionGroup.Index, $versionGroup.Length).Insert($versionGroup.Index, $Version)
    Set-ManifestText $cargoPath $cargoText
    Set-ManifestText $packagePath $packageText

    # 只更新工作区包的锁记录，不升级已锁定的外部依赖。
    Write-Host '同步 Cargo 锁文件……'
    & cargo update --workspace
    Assert-Command '同步 Cargo 锁文件'
    Write-Host '读取 Cargo 目标目录……'
    $metadataText = & cargo metadata --format-version 1 --no-deps
    Assert-Command '读取 Cargo 元数据'
    $metadata = ($metadataText -join "`n") | ConvertFrom-Json
    $exePath = Join-Path $metadata.target_directory ($script:ReleaseTarget + '\release\nianlai.exe')
    $rustc = & rustc --version
    Assert-Command '读取 Rust 编译器版本'

    Write-Host '安装前端依赖（使用冻结锁文件）……'
    & $env:ComSpec /d /c 'pnpm install --frozen-lockfile'
    Assert-Command '安装前端依赖'
    if ($SkipBuild) {
        Write-Host '已跳过正式版构建；将打包已有程序，请自行确认其内嵌版本。'
    } else {
        Write-Host '开始正式版构建（不生成安装包）……'
        # 显式指定目标，避免 Cargo 配置改变输出路径后误取默认目录的旧程序。
        $buildCommand = 'pnpm tauri build --no-bundle --target ' + $script:ReleaseTarget
        & $env:ComSpec /d /c $buildCommand
        Assert-Command '正式版构建'
    }
    if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        throw ("找不到程序：{0}；请先完成构建。" -f $exePath)
    }
    $gitStatus = @(& git status --porcelain=v1 --untracked-files=all)
    Assert-Command '记录最终 Git 状态'
    Assert-PortableExecutable $exePath
    $sourceExeHash = Get-Sha256 $exePath
    $sourceExeTime = (Get-Item -LiteralPath $exePath).LastWriteTimeUtc.ToString('o')

    [IO.Directory]::CreateDirectory($outputPath) | Out-Null
    $staging = Join-Path $outputPath ('.nianlai-release-' + [Guid]::NewGuid().ToString('N'))
    $payload = Join-Path $staging 'payload'
    [IO.Directory]::CreateDirectory($payload) | Out-Null
    $packagedExe = Join-Path $payload 'nianlai.exe'
    Copy-Item -LiteralPath $exePath -Destination $packagedExe
    $packagedExeHash = Get-Sha256 $packagedExe
    if ($packagedExeHash -cne $sourceExeHash) {
        throw '打包复制后的程序哈希与构建结束时不一致，文件可能被其他构建覆盖；已停止发布。'
    }
    Assert-PortableExecutable $packagedExe
    $instructions = @"
拈来 v$Version · Windows x64 便携版

运行：将 ZIP 完整解压到可写文件夹，双击 nianlai.exe，无需安装。
运行前需要 Microsoft Edge WebView2 运行时（Windows 11 通常已自带）；若缺失，请先安装微软的 WebView2 Evergreen 运行时。
首次运行若遇到 Windows SmartScreen 提示，请在确认文件来源后选择“更多信息 → 仍要运行”。此版本未签名。

使用：默认按 $($script:UsageDefaults.Hotkey) 呼出面板，可在托盘菜单“设置…”里改。
设置文件：$($script:UsageDefaults.SettingsFile)
数据目录：$($script:UsageDefaults.DataDirectory)
日志目录：$($script:UsageDefaults.LogDirectory)
退出：$($script:UsageDefaults.Exit)
$($script:UsageDefaults.Instance)
$($script:UsageDefaults.AutoStart)
便携版表示无需安装，历史数据仍保存在上述用户目录中。

----------------------------------------

Nianlai v$Version · Windows x64 portable

To run: unzip everything into a folder you can write to and double-click nianlai.exe. There is nothing to install.
It needs the Microsoft Edge WebView2 Runtime (included in Windows 11). If it is missing, install Microsoft's WebView2 Evergreen Runtime first.
This version is not code-signed. If Windows SmartScreen stops it, make sure the file came from a source you trust, then choose "More info" and "Run anyway".

To use: press $($script:UsageDefaults.HotkeyEnglish) to open the panel. You can change the hotkey in Settings from the tray menu.
The language follows your system. You can choose another one in Settings, on the General page.
Settings: $($script:UsageDefaults.SettingsFile)
Data: $($script:UsageDefaults.DataDirectory)
Logs: $($script:UsageDefaults.LogDirectory)
To quit: right-click the tray icon and choose Quit, or press Ctrl+Alt+Shift+Q.
To start Nianlai when you sign in, turn it on in the tray menu.
"@
    Write-ReleaseText (Join-Path $payload '使用说明.txt') ($instructions + "`r`n")

    $zipName = "nianlai-$Version-windows-x64-portable.zip"
    $checksumName = "nianlai-$Version.sha256"
    $temporaryZip = Join-Path $staging $zipName
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($payload, $temporaryZip, [IO.Compression.CompressionLevel]::Optimal, $false)
    $zipHash = Get-Sha256 $temporaryZip
    Write-ReleaseText (Join-Path $staging $checksumName) ("$zipHash *$zipName`r`n")
    $buildInfo = [ordered]@{
        version = $Version
        git_commit = $gitCommit
        git_dirty = ($gitStatus.Count -gt 0)
        # 跳过构建或源码有改动时，不能声称程序对应某个干净提交。
        source_commit = $(if (-not $SkipBuild -and $gitStatus.Count -eq 0) { $gitCommit } else { $null })
        release_target = $script:ReleaseTarget
        build_time_utc = $sourceExeTime
        packaged_at_utc = [DateTime]::UtcNow.ToString('o')
        rustc_version = ($rustc -join ' ')
        skip_build = [bool]$SkipBuild
        source_exe_sha256 = $sourceExeHash
        exe_sha256 = $packagedExeHash
    }
    Write-ReleaseText (Join-Path $staging 'build-info.json') (($buildInfo | ConvertTo-Json) + "`r`n")
    foreach ($name in @($zipName, $checksumName, 'build-info.json')) {
        Move-Item -LiteralPath (Join-Path $staging $name) -Destination (Join-Path $outputPath $name) -Force
    }
    Write-Host ("发布完成：{0}" -f (Join-Path $outputPath $zipName))
    Write-Host ("校验文件：{0}" -f (Join-Path $outputPath $checksumName))
    Write-Host ("构建信息：{0}" -f (Join-Path $outputPath 'build-info.json'))
} catch {
    Write-Host ("发布失败：{0}" -f $_.Exception.Message) -ForegroundColor Red
    exit 1
} finally {
    if ($staging -and (Test-Path -LiteralPath $staging)) {
        # 删除前确认解析后的绝对路径仍位于输出目录，只清理本次创建的暂存目录。
        $resolvedStaging = (Resolve-Path -LiteralPath $staging).Path
        $outputPrefix = [IO.Path]::GetFullPath($outputPath).TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
        if ($resolvedStaging.StartsWith($outputPrefix, [StringComparison]::OrdinalIgnoreCase) -and
            [IO.Path]::GetFileName($resolvedStaging) -like '.nianlai-release-*') {
            Remove-Item -LiteralPath $resolvedStaging -Recurse -Force
        }
    }
    Pop-Location
}
