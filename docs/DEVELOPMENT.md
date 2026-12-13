# 当前软件：V-Play 0.2（待用户亲自验收）

唯一导航：`outputs/README_从这里开始.txt`。
最新版ZIP与展开程序只放在`outputs/00_当前版本/`；双击`portable/启动V-Play.cmd`。
采用获准的129棋位实验配置，复用0.1.1摆棋、走棋、存档和复盘，新增全明限深团队minimax分析。
先载入F02，明确选择顺序，比较深度1与2；可见真实反吃线路、节点与分项，评分不是胜率。
完整报告见`docs/reports/VPLAY_0_2_DELIVERY.md`；玩家指南见`docs/user-guides/VPLAY_0_2_PLAYER_GUIDE.md`。
0.1.1保留在8837a9a及历史便携包，仍未宣称玩家验收通过；0.1旧版曾被用户拒绝。
交付后停止，正式JGS、暗棋/IS-MCTS、R3B/R3C继续阻塞，V-Evidence冻结155d732。

---

# 四国军旗：离线复盘与分析核心

Rust stable workspace。规范按 `AGENTS.md`、`RULES.md`、`SPEC.md` 与
`CODEX_TASK_R2.md` 执行；所有待确认选择见 `QUESTIONS.md`。
已实现棋盘v2、走法、全知模拟、事件、信息投影、布阵生成、一致性信念采样，
并保留首轮的离线.jgs布阵导入。R3A已依据用户提供的报告/参考程序生成
`data/board.json`：145点、324条公路、104条铁路（100条基础边+4条明确弧线）；逐边来源单独存档。
replay2记录14已回归通过，真实棋谱验收仍有身份/战斗状态冲突；正式JGS后续链路仍阻塞。
V-Play0.2仅为用户独立放行的手工全明限深入口，不解除上述阻塞。
详见 `docs/ROADMAP.md` 和 `QUESTIONS.md`，结构通过不等于真实棋谱通过。

## 构建与验收

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --release --locked -p junqi-cli -- simulate --games 2000 --seed 20261107 --allow-synthetic --assume-provisional
```

GitHub Actions配置上述检查（含metadata隔离测试）；本机已实际完成100000局，
零不变量违例。详见 `docs/validation.md`，含方法、频数阈值、基准与复现命令。
Windows需要Rust stable及链接工具；Linux CI使用相同源码。
首次构建需要获取Cargo.lock依赖，此后可加 `--offline`。

## 依赖方向与隐藏信息隔离

箭头表示“依赖于”。

```mermaid
graph TD
  cli[junqi-cli] --> sim[junqi-sim]
  cli --> replay[junqi-replay]
  cli --> core[junqi-core]
  sim --> info[junqi-info]
  sim --> core
  info --> core
  replay --> core
  engine[junqi-engine] --> info
  engine --> core
  play[junqi-play] --> engine
  play --> info
  play --> sim
  play --> core
```

`GameState`只在sim定义。core/info/engine均不依赖sim；隔离测试调用真实
`cargo metadata`检查依赖闭包（含间接依赖）。`OppToken`只有可见的known身份，
无真值字段；compile_fail示例额外检查公开API。sim可以将全知状态投影为InfoState，
info可独立消费事件重建相同视角。engine全明入口只接收InfoState，sim规则由应用提供只读领域适配。

布阵生成器放core，因为只需规则与Layout；信念采样器放info，因为只需可见观测。
完整世界猜测保存在Determinization中，与全知GameState类型分离。

## 命令

```text
cargo run -p junqi-cli -- import-jgs tests/fixtures/sample_layout_only.jgs
cargo run -p junqi-cli -- validate-board tests/fixtures/synthetic_play_v2.json --allow-synthetic
cargo run -p junqi-cli -- validate-board data/board.json
```

第三条检查人工规范模型的结构。默认文件加载拒绝synthetic，不生成替代棋盘。
直接使用二进制时命令名为 `junqi`，`--help`列出用法。
stdout为JSON，stderr为错误或显式启用预设后的完整假设清单。
成功退出0、数据/IO/不变量错误退出1、用法错误退出2。支持中文文件路径。

`provisional_v1()`不是QQ已确认规则；对局需要的null/unconfirmed字段会返回
`UnresolvedRule(字段名)`。例如投降结局仍未决，不会自动套用逃跑规则。
合成模拟同时需要 `--allow-synthetic --assume-provisional`，结果只用于一致性验收。
100000局脚本：PowerShell `tools/nightly_sim.ps1` 或 `sh tools/nightly_sim.sh`。

`.jgs`导入仍只读四方初始布阵，GBK失败保留hex，未知字段完整存档在raw_unknown；
Rust产品不调用参考Python脚本；独立Python审计只分析用户自有的棋谱文件。

协议/API见 `docs/protocol.md`；v2节点/续行/slot规则见 `docs/board-schema.md`。
R3A材料已入库 `materials/jgs-v2/`。可用以下命令复现当前验收状态：

```text
python -m unittest discover -s tools/tests -v
python tools/audit_replay_prefix.py --output work/replay-prefix.json
python tools/audit_jgs_strict_prefix.py --output work/strict-prefixes.json materials/jgs-v2/replay1.jgs materials/jgs-v2/replay2.jgs materials/jgs-v2/replay3.jgs
cargo run --release --locked -p junqi-cli -- simulate --board data/board.json --games 100000 --seed 20261107 --assume-provisional
```

第二条验证记录14修复后返回0；第三条严格前缀审计当前返回1，CI独立验收任务
保留红色。后续b1实验支持#35同尽清空、#37守胜，replay2的80步占位/几何一致，
但#35/#68/#78原始棋种与战果矛盾；正式身份/解码按负责人边界停止，不能据实验绿灯。
实验入口（不导出正式事件）：`python tools/audit_b1_hypothesis.py --experimental-b1-outcomes --output work/b1-hypothesis.json`。
