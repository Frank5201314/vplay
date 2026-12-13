param([switch]$SkipBuild,[switch]$Publish)
$ErrorActionPreference='Stop'
$vplayRoot=[IO.Path]::GetFullPath((Split-Path $PSScriptRoot -Parent))
$vplayStage=[IO.Path]::GetFullPath((Join-Path $vplayRoot 'outputs/99_临时测试/vplay-0.2'))
$vplayBundle=Join-Path $vplayStage 'portable'
$vplayStatus=Get-Content -LiteralPath (Join-Path $vplayRoot 'data/analysis-status.json') -Raw | ConvertFrom-Json
if($vplayStatus.approval -ne 'explicit_user_approval_25152d1_2026_11_11' -or $vplayStatus.user_acceptance -ne 'pending'){throw '缺少本支线明确授权或错误的用户验收声明'}
if($Publish -and $vplayStatus.implementation_status -ne 'ready_for_player_review'){throw '分析验收尚未完成，拒绝生成最新版ZIP'}
Push-Location $vplayRoot
try {
    if(-not $SkipBuild){cargo build -p junqi-play --release --locked;if($LASTEXITCODE -ne 0){throw 'Release build failed'}}
    New-Item -ItemType Directory -Force -Path $vplayBundle,(Join-Path $vplayBundle 'data'),(Join-Path $vplayBundle '示例/分析固定局面'),(Join-Path $vplayBundle '验收材料/固定局面原始契约') | Out-Null
    foreach($vplayName in @('board.json','board-layout.json','vplay-release-status.json','analysis-status.json')){Copy-Item -LiteralPath (Join-Path $vplayRoot "data/$vplayName") -Destination (Join-Path $vplayBundle "data/$vplayName") -Force}
    Copy-Item -LiteralPath (Join-Path $vplayRoot 'target/release/junqi-play.exe') -Destination $vplayBundle -Force
    foreach($vplayName in @('启动V-Play.cmd','使用说明.txt')){Copy-Item -LiteralPath (Join-Path $vplayRoot "vplay/$vplayName") -Destination $vplayBundle -Force}
    Copy-Item -LiteralPath (Join-Path $vplayRoot 'docs/reports/VPLAY_0_2_DELIVERY.md') -Destination (Join-Path $vplayBundle '验收报告.md') -Force
    Copy-Item -LiteralPath (Join-Path $vplayRoot 'docs/user-guides/VPLAY_0_2_PLAYER_GUIDE.md') -Destination (Join-Path $vplayBundle '玩家指南.md') -Force
    cargo run --release --locked -p junqi-play --example export_analysis_examples -- --output (Join-Path $vplayBundle '示例/分析固定局面')
    if($LASTEXITCODE -ne 0){throw '无法用Rust导出可加载的固定局面存档'}
    foreach($vplayFile in Get-ChildItem -LiteralPath (Join-Path $vplayRoot 'tests/fixtures/open-analysis') -File){Copy-Item -LiteralPath $vplayFile.FullName -Destination (Join-Path $vplayBundle '验收材料/固定局面原始契约') -Force}
    Copy-Item -LiteralPath (Join-Path $vplayRoot 'tests/fixtures/open-analysis-performance/perf_100_confirmed.json') -Destination (Join-Path $vplayBundle '验收材料/100子性能输入原件.json') -Force
    foreach($vplayName in @('01-F02深度2-真实计算-Edge.png','02-诱饵反吃明细与真实线路-Edge.png','03-中央铁路验证路径-Edge.png','04-1280小窗口实际布局-Edge.png','05-100子20000节点-Edge.png','EDGE_02_REPORT.json','EDGE_02_PERFORMANCE.json','STRENGTH_REPORT.json','SEARCH_BENCH.json','DOMAIN_MICROBENCH.json','STRICT_JGS.json','MACHINE.json','TEST_REPORT.json','COMMITS.json')){
        $vplayEvidence=Join-Path $vplayStage $vplayName
        if(-not(Test-Path -LiteralPath $vplayEvidence)){throw "缺少实际验收证据：$vplayName"}
        Copy-Item -LiteralPath $vplayEvidence -Destination (Join-Path $vplayBundle '验收材料') -Force
    }
    foreach($vplayName in @('VPLAY_0_2_STRENGTH.md','VPLAY_0_2_PERFORMANCE.md','VPLAY_0_2_PERFORMANCE_INPUT.md')){Copy-Item -LiteralPath (Join-Path $vplayRoot "docs/reports/$vplayName") -Destination (Join-Path $vplayBundle '验收材料') -Force}
    if(Test-Path -LiteralPath (Join-Path $vplayStage 'LAUNCHER_SMOKE.json')){Copy-Item -LiteralPath (Join-Path $vplayStage 'LAUNCHER_SMOKE.json') -Destination (Join-Path $vplayBundle '验收材料') -Force}
} finally {Pop-Location}
if(-not $Publish){Write-Output "Staged portable; no ZIP created: $vplayBundle";exit 0}

$vplayCurrent=[IO.Path]::GetFullPath((Join-Path $vplayRoot 'outputs/00_当前版本'))
$vplayHistoryRoot=[IO.Path]::GetFullPath((Join-Path $vplayRoot 'outputs/90_历史版本'))
$vplayArchive=[IO.Path]::GetFullPath((Join-Path $vplayHistoryRoot 'vplay-0.1.1-8837a9a'))
if(-not $vplayArchive.StartsWith($vplayHistoryRoot+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw '历史归档目标不在已验证目录内'}
if(Test-Path -LiteralPath $vplayArchive){throw '旧版归档目录已存在，拒绝覆盖或重复归档'}
$vplayInventory=@(Get-ChildItem -LiteralPath $vplayCurrent -Recurse -File | ForEach-Object {@{relative=$_.FullName.Substring($vplayCurrent.Length+1);source=$_.FullName;destination=(Join-Path $vplayArchive $_.FullName.Substring($vplayCurrent.Length+1));sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash}})
$vplayItems=@(Get-ChildItem -LiteralPath $vplayCurrent -Force)
foreach($vplayItem in $vplayItems){if(-not [IO.Path]::GetFullPath($vplayItem.FullName).StartsWith($vplayCurrent+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw '归档源越界'}}
@{source=$vplayCurrent;destination=$vplayArchive;files=$vplayInventory} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $vplayStage 'ARCHIVE_PLAN.json') -Encoding utf8
$vplayInventory | ForEach-Object {"$($_.source) -> $($_.destination)"} | Set-Content -LiteralPath (Join-Path $vplayStage '拟移动旧版文件清单.txt') -Encoding utf8
Write-Output "Archive plan written before moving $($vplayInventory.Count) files: $vplayCurrent -> $vplayArchive"
New-Item -ItemType Directory -Path $vplayArchive | Out-Null
foreach($vplayItem in $vplayItems){Move-Item -LiteralPath $vplayItem.FullName -Destination $vplayArchive}
foreach($vplayFile in $vplayInventory){if((Get-FileHash -LiteralPath $vplayFile.destination -Algorithm SHA256).Hash -ne $vplayFile.sha256){throw "历史文件校验失败：$($vplayFile.relative)"}}
@{files=$vplayInventory.Count;hashes_identical=$true;deletions=0} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $vplayStage 'ARCHIVE_VERIFIED.json') -Encoding utf8
$vplayDestination=[IO.Path]::GetFullPath((Join-Path $vplayCurrent 'portable'))
if(-not $vplayDestination.StartsWith($vplayCurrent+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -or -not [IO.Path]::GetFullPath($vplayBundle).StartsWith($vplayStage+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw '发布移动路径越界'}
Move-Item -LiteralPath $vplayBundle -Destination $vplayDestination
Copy-Item -LiteralPath (Join-Path $vplayDestination '使用说明.txt') -Destination (Join-Path $vplayCurrent '启动说明.txt')
Copy-Item -LiteralPath (Join-Path $vplayDestination '验收报告.md') -Destination (Join-Path $vplayCurrent '验收报告.md')
$vplayZip=Join-Path $vplayCurrent 'junqi-vplay-0.2-windows.zip'
if(Test-Path -LiteralPath $vplayZip){throw '拒绝重复生成最新版ZIP'}
Compress-Archive -Path (Join-Path $vplayDestination '*') -DestinationPath $vplayZip
$vplayCommit=& git -c "safe.directory=$vplayRoot" rev-parse HEAD
@{version='0.2.0';commit=$vplayCommit;user_acceptance='pending';package=(Split-Path $vplayZip -Leaf);bytes=(Get-Item -LiteralPath $vplayZip).Length;sha256=(Get-FileHash -LiteralPath $vplayZip -Algorithm SHA256).Hash;startup=(Join-Path $vplayDestination '启动V-Play.cmd');archived_v011=$vplayArchive} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $vplayCurrent 'PACKAGE.json') -Encoding utf8
@"
从这里开始 — V-Play 0.2（待玩家亲自验收）
日期：2026-11-11
commit：$vplayCommit
唯一当前启动位置：$(Join-Path $vplayDestination '启动V-Play.cmd')
唯一Windows便携ZIP：$vplayZip
完整解压后双击启动V-Play.cmd，无需Rust/Node/Python。
先载入F02反吃题、明确选择四方顺序，比较深度1与2，再查看实际反吃线路。
验收报告：$(Join-Path $vplayCurrent '验收报告.md')
0.1.1原包及报告已逐字节校验归档：$vplayArchive
本版本未通过用户验收，不称稳定版；启发分不是胜率。正式JGS/暗棋/IS-MCTS/R3B/R3C仍阻塞。
开发已停止，等待用户实际验收。
"@ | Set-Content -LiteralPath (Join-Path $vplayRoot 'outputs/README_从这里开始.txt') -Encoding utf8
Get-Item -LiteralPath $vplayZip | Select-Object FullName,Length
