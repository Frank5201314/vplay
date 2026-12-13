# V-Play 0.2 Windows 桌面版

解压 Windows x64 便携包，双击 `V-Play.exe` 打开独立窗口。桌面窗口使用系统的 Microsoft WebView2 Runtime。
使用说明见使用说明.txt；实际运行截图、能力/性能证据、失败项与限制见docs/reports/VPLAY_0_2_DELIVERY.md。
V-Play 棋盘 v3 定义 129 个落点、16 个内部节点及 Q58/Q59 铁路更正。Rust 在启动时校验拓扑和显示坐标。
根目录的 `data/board.json` 是旧存档识别及证据工具使用的 v2 棋盘。
右侧明棋分析使用确定性的团队 minimax 和 alpha-beta，按子力、铁路机动、队友接应、行营、战术压制和中央控制评分。可选 1–10 层，默认 4 层和 20,000 个搜索节点。每层对应一手，结果显示实际完成深度。
D10 在真实棋盘拓扑上展示 10 层和六种首着。复盘时可开启逐手分析，对照实战与引擎首选，并逐手查看备选变招。
编辑区支持导入或导出一个座位的完整布阵。四方交换模板时按玩家视角转换列序。
公开棋谱源支持跟随远端完整棋谱快照。可使用来源发布的行动方和顺序自动分析，也支持自选推演顺序。协议和接入条件见 `docs/vplay-live-feed.md`。
Edge 验收脚本在 `vplay/tests`，布阵和复盘对照使用 `acceptance_workflows.cjs`。
开发启动：`cargo run -p junqi-play -- --board data/vplay-board.json`。发布包把这份棋盘放在 `data/board.json`。棋位与存档版本见 `docs/vplay-board-v3.md`。
Windows 打包：`./tools/package_vplay_board_v3.ps1 -OutputZip <ZIP路径>`。
顶部支持本地 JGS 导入。明牌和四暗均提供当前形势分。四暗分析可同时检查两家对手各自的一手反击，并取风险较大的一路。
