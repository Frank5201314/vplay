param([switch]$SkipBuild,[switch]$Publish)
$ErrorActionPreference='Stop'
$vplayRoot=Split-Path $PSScriptRoot -Parent
$vplayRelease=Get-Content -LiteralPath (Join-Path $vplayRoot 'data/vplay-release-status.json') -Raw | ConvertFrom-Json
$vplayLayout=Get-Content -LiteralPath (Join-Path $vplayRoot 'data/board-layout.json') -Raw | ConvertFrom-Json
if($vplayRelease.board_review_status -ne 'ready_for_player_review' -or $vplayLayout.ruling_status -ne 'approved_vplay_only' -or $vplayLayout.rear_rail_correction.authorization -ne 'explicit_user_approval_Q59'){throw '棋盘配置或原图复核尚未完成，拒绝生成交付包'}
if(-not $SkipBuild){Push-Location $vplayRoot;try{cargo build -p junqi-play --release --locked;if($LASTEXITCODE -ne 0){throw 'Release build failed'}}finally{Pop-Location}}
$vplayStage=Join-Path $vplayRoot 'outputs/99_临时测试/vplay-0.1.1'
$vplayBundle=Join-Path $vplayStage 'portable'
New-Item -ItemType Directory -Force -Path (Join-Path $vplayBundle 'data'),(Join-Path $vplayBundle '示例'),(Join-Path $vplayBundle '验收材料') | Out-Null
foreach($vplayName in @('board.json','board-layout.json','vplay-release-status.json')){Copy-Item -LiteralPath (Join-Path $vplayRoot "data/$vplayName") -Destination (Join-Path $vplayBundle "data/$vplayName") -Force}
Copy-Item -LiteralPath (Join-Path $vplayRoot 'target/release/junqi-play.exe') -Destination (Join-Path $vplayBundle 'junqi-play.exe') -Force
foreach($vplayName in @('启动V-Play.cmd','使用说明.txt')){Copy-Item -LiteralPath (Join-Path $vplayRoot "vplay/$vplayName") -Destination $vplayBundle -Force}
Copy-Item -LiteralPath (Join-Path $vplayRoot 'docs/reports/VPLAY_0_1_1_DELIVERY.md') -Destination (Join-Path $vplayBundle '验收报告.md') -Force
Copy-Item -LiteralPath (Join-Path $vplayRoot 'docs/vplay-profile.md') -Destination (Join-Path $vplayBundle '验收材料/专用配置说明.md') -Force
Copy-Item -LiteralPath (Join-Path $vplayStage '测试用100子示例.json') -Destination (Join-Path $vplayBundle '示例/完整示例布阵.json') -Force
foreach($vplayName in @('00-空棋盘-Edge.png','01-完整棋盘-Edge.png','02-合法走法与攻击-Edge.png','03-走棋与战斗-Edge.png','04-逐步复盘-Edge.png','05-较小窗口-Edge.png','QQ与VPlay并排对照.png','铁路公路行营九宫放大.png','EDGE_011_REPORT.json','24段连接核验.json','TEST_REPORT.json','COMMITS.json','LAUNCHER_SMOKE.json')){
    $vplaySource=Join-Path $vplayStage $vplayName
    if(Test-Path -LiteralPath $vplaySource){Copy-Item -LiteralPath $vplaySource -Destination (Join-Path $vplayBundle '验收材料') -Force}
}
if(-not $Publish){Write-Output "Staged portable (no ZIP generated): $vplayBundle";exit 0}
$vplayCurrent=[IO.Path]::GetFullPath((Join-Path $vplayRoot 'outputs/00_当前版本'))
New-Item -ItemType Directory -Force -Path $vplayCurrent | Out-Null
if(@(Get-ChildItem -LiteralPath $vplayCurrent -Force).Count -ne 0){throw '00_当前版本非空。先列清单并归档旧版本，不覆盖已有交付。'}
$vplayDestination=[IO.Path]::GetFullPath((Join-Path $vplayCurrent 'portable'))
$vplayCheckedStage=[IO.Path]::GetFullPath($vplayBundle)
if(-not $vplayDestination.StartsWith($vplayCurrent+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -or -not $vplayCheckedStage.StartsWith([IO.Path]::GetFullPath((Join-Path $vplayRoot 'outputs/99_临时测试'))+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw 'Publish move outside verified output roots'}
$vplayMovePlan=@{source=$vplayCheckedStage;destination=$vplayDestination;files=@(Get-ChildItem -LiteralPath $vplayBundle -Recurse -File | ForEach-Object {$_.FullName})}
$vplayMovePlan | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $vplayStage '发布移动清单.json') -Encoding utf8
Write-Output "Planned verified move: $vplayCheckedStage -> $vplayDestination"
Move-Item -LiteralPath $vplayCheckedStage -Destination $vplayDestination
Copy-Item -LiteralPath (Join-Path $vplayDestination '使用说明.txt') -Destination (Join-Path $vplayCurrent '启动说明.txt') -Force
Copy-Item -LiteralPath (Join-Path $vplayDestination '验收报告.md') -Destination (Join-Path $vplayCurrent '验收报告.md') -Force
$vplayZip=Join-Path $vplayCurrent 'junqi-vplay-0.1.1-windows.zip'
Compress-Archive -Path (Join-Path $vplayDestination '*') -DestinationPath $vplayZip
Get-Item -LiteralPath $vplayZip | Select-Object FullName,Length
Get-FileHash -LiteralPath $vplayZip -Algorithm SHA256
