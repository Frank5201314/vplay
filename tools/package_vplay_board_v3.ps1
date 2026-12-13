param(
    [Parameter(Mandatory)]
    [string]$OutputZip
)

$ErrorActionPreference = 'Stop'
$vplayRoot = Split-Path -Parent $PSScriptRoot
$vplayZip = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputZip)
if (Test-Path -LiteralPath $vplayZip) {
    throw "目标文件已存在：$vplayZip"
}
if (-not (Test-Path -LiteralPath (Split-Path -Parent $vplayZip) -PathType Container)) {
    throw "输出目录不存在：$vplayZip"
}

$vplayStage = Join-Path $vplayRoot ("work/vplay-board-v3-" + [Guid]::NewGuid().ToString('N'))
$vplayData = Join-Path $vplayStage 'data'
$vplayExamples = Join-Path $vplayStage '示例/分析固定局面'
New-Item -ItemType Directory -Path $vplayData, $vplayExamples -Force | Out-Null

Push-Location $vplayRoot
try {
    cargo build --release --locked -p junqi-play
    if ($LASTEXITCODE -ne 0) { throw 'V-Play release 构建失败' }

    $vplayCargo = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw '读取 Cargo 构建目标目录失败' }
    Copy-Item -LiteralPath (Join-Path $vplayCargo.target_directory 'release/junqi-play.exe') -Destination $vplayStage
    & (Join-Path $PSScriptRoot 'build_vplay_desktop.ps1') -OutputDirectory $vplayStage
    Copy-Item -LiteralPath 'data/vplay-board.json' -Destination (Join-Path $vplayData 'board.json')
    Copy-Item -LiteralPath 'data/board-layout.json' -Destination $vplayData
    Copy-Item -LiteralPath 'data/vplay-endgames.json' -Destination $vplayData
    Copy-Item -LiteralPath 'vplay/启动V-Play.cmd', 'vplay/使用说明.txt', 'vplay/快速开始-导入与四暗.txt' -Destination $vplayStage
    Copy-Item -LiteralPath 'docs/vplay-board-v3.md' -Destination (Join-Path $vplayStage '棋盘与布阵编号.md')
    Copy-Item -LiteralPath 'docs/user-guides/VPLAY_0_2_PLAYER_GUIDE.md' -Destination (Join-Path $vplayStage '玩家指南.md')
    Copy-Item -LiteralPath 'docs/reports/VPLAY_PRESSURE_BENCHMARK.md' -Destination (Join-Path $vplayStage '引擎压制对测.md')
    Copy-Item -LiteralPath 'docs/reports/VPLAY_WORKFLOWS.md' -Destination (Join-Path $vplayStage '布阵与复盘.md')
    Copy-Item -LiteralPath 'docs/vplay-live-feed.md' -Destination (Join-Path $vplayStage '公开棋谱源接入.md')
    Copy-Item -LiteralPath 'docs/reports/VPLAY_PENGFEI_COMPARISON.md' -Destination (Join-Path $vplayStage '产品对标.md')
    Copy-Item -LiteralPath 'tests/fixtures/vplay-opening.east.json' -Destination (Join-Path $vplayStage '示例/东方布阵模板.json')

    cargo run --release --locked -p junqi-play --example export_analysis_examples -- --output $vplayExamples --board-v3
    if ($LASTEXITCODE -ne 0) { throw '导出 v3 示例存档失败' }
    $vplayLiveExample = [ordered]@{
        format = 'junqi-vplay-live'
        live_version = 1
        game_id = 'vplay-f02-example'
        sequence = 0
        active_seat = 0
        turn_order = @(0, 1, 2, 3)
        save = Get-Content -LiteralPath (Join-Path $vplayExamples 'F02.json') -Encoding utf8 -Raw | ConvertFrom-Json
    }
    $vplayLiveExample | ConvertTo-Json -Depth 50 | Set-Content -LiteralPath (Join-Path $vplayStage '示例/公开棋谱源示例.json') -Encoding utf8

    Compress-Archive -Path (Join-Path $vplayStage '*') -DestinationPath $vplayZip
    Get-Item -LiteralPath $vplayZip
} finally {
    Pop-Location
}
