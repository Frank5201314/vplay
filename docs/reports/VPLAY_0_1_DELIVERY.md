# V-Play 0.1 交付与验收报告

日期：2026-11-08。用户批准P0提案290e44f后实施，分支codex/v-play-0-1。
本轮止于0.1，等待用户验收。正式JGS、AI/IS-MCTS、R3B/R3C继续阻塞。

## 启动与使用

便携包：outputs/junqi-vplay-0.1-windows.zip。解压整个包，双击“启动V-Play.cmd”，也可双击junqi-play.exe。
程序优先打开已安装的Edge；若未自动打开，复制控制台的http://127.0.0.1地址到浏览器。
仅监听本机随机端口。关闭控制台或Ctrl+C结束；退出前保存JSON。不要求安装Rust/Node/Python。
开发命令：cargo run -p junqi-play -- --board data/board.json。

选座位、选棋种、点格摆棋；可先用“练习局面”。展开实验配置，阅读勾选后开始操作。
选择当前行动方，点棋子再点绿色合法目的地。全部移动/战斗由Rust执行，非法动作不改棋盘。
撤销/重做和复盘箭头、滑条共用历史。保存下载独立JSON，加载须经Rust完整重放。
重新开局恢复初态并清空历史；在旧步骤新走棋会替换未来分支。返回编辑前提示保存旧历史。
人工局面允许未摆满；完整开局可单独调用原Layout检查。没有开局可达性认证。

## 分阶段提交

| 单元 | 提交 | 验收 |
|---|---|---|
| P1 人工局面 | 3b90d7c | 先有缺失API红测，再实现节点/占位/库存检查；Rust66项通过 |
| P2 移动/战斗 | c316249 | 先红后绿；复用core走法和战斗，原子处理未决项；Rust69项通过 |
| P3 存档/历史 | 727a7b4 | 先红后绿；完整历史校验、撤销重做、分支、重开；Rust71项通过 |
| P4 本机界面 | 2c6aabd | 渲染/API先红后绿；Rust73项、中文页面和真实Edge验收通过 |
| P5 便携交付 | 见outputs/v-play-0.1/COMMITS.json | 包结构先因无EXE报红，随后release便携包及包内程序复验通过 |

所有原Rust规则测试保留；原64项加9项新测试共73项。未修改规则引擎、原模拟器推进代码或测试预期。
公开新API/独立JSON/本机传输说明在docs/protocol.md；事件v1保持不变。

## 已通过的检查

- cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked -- -D warnings、cargo test --workspace --locked：73项Rust测试通过（包括原依赖隔离断言）。
- 现有tools Python测试16项、冻结查看器Python测试10项通过；原查看器渲染断言和人工JSON 5组通过；V-Play渲染断言、JS语法检查通过。
- 真正启动release便携包EXE，子进程PATH仅保留Windows/System32，移除开发路径，仍能提供可操作页面。
- Microsoft Edge 157.0.4341.42，Playwright JavaScript API的msedge通道，headless=true，使用本机已安装Edge；不是备用Chromium，也不是静态预览。
- Edge鼠标操作：手摆四家5子，超库存拒绝、实验同意检查、合法格高亮、非法走棋拒绝、连续两次吃子、撤销/重做、实际JSON下载、重新开局、实际文件加载、逐步回放、非法历史拒绝且保留会话、刷新恢复、390px窄屏无横向溢出；另核对未裁定司令/吃旗效果停止且棋局不变、明确选择实验吃旗/清场后的整步撤销重做；18条验收记录通过。
- 浏览器JavaScript错误0，外部请求0。缺少本机会话令牌和外部Origin请求被拒绝。
- Windows原生cmd入口在中文路径下以--no-open启动，HTTP200。此项单测未点击桌面图标，也未测试默认自动打开浏览器；完整页面功能通过上述真实Edge验收。
- 与冻结MVP原包逐字节核对169个未授权改动的原文件，全部不变；包括RULES、board、core、原测试、CI、原样本和V-Evidence。

详细证据：outputs/v-play-0.1/TEST_REPORT.json、EDGE_ACCEPTANCE.json、LAUNCHER_SMOKE.json及logs/。
实际运行截图：01-初始棋盘-Edge.png、02-合法走法-Edge.png、03-走棋过程-Edge.png、04-逐步复盘-Edge.png、05-窄屏-Edge.png。

## 仍然失败的严格审计

三份原始JGS严格审计实际退出码仍为1，未修改预期、未忽略错误。
重跑输出与outputs/round3a-104/strict-prefixes.json逐字段相同：

| 样本 | 最长有效前缀 | 首个阻塞 |
|---|---:|---|
| replay1 | 21 | illegal_geometry |
| replay2 | 72 | immobile_source |
| replay3 | 29 | illegal_geometry |

这不代表正式解码通过；人工身份/b1/f5证据继续待复核。本软件不读取JGS。

## 剩余问题和范围限制

- 129点规范与145点数据差异尚待人工裁定，原RULES.md未改。
- 座位映射、0/2对家、铁路阻挡、弧线续行/段数、同级战果、司令亮旗、吃旗前提及灭家后棋子政策均保留实验标记或null，不升级为QQ真规则。
- 军旗/司令相关null字段一旦需要，整次操作报UnresolvedRule且不提交。界面提示相应字段；可返回编辑选择明确的本地实验配置。
- 0.1只实现明棋人工操作：无自动行棋顺序、计时、无棋可走判负、70步判和、积分、队伍终局或隐藏视角。局面可连续操作不等于完整QQ规则验收。
- 一个进程共享一份内存会话；不自动保存硬盘。关闭程序前下载JSON。存档限制4MB/10000步。
- Windows x64本机release包已运行；未在另一台全新Windows或其他系统测试，桌面双击的浏览器自动打开路径待用户最终体验确认。
- 无本轮性能算法改动，未重复10万局/NPS基准，不把已有合成自对弈当作本软件规则真实性证据。

交付后停止，等待用户验收；不自动启动0.2、正式解码、AI或R3B/R3C。
