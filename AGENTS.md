# AGENTS.md — 给 Codex 的工程约定

## 项目
四国军旗（QQ 版四暗）分析引擎。设计见 `SPEC.md`，规则见 `RULES.md`。

## 硬性规则

1. **规则以 `RULES.md` 为依据。** 2026-12-12 确认的 v4 标准分析与对打规则使用 `RulesConfig::standard()`。尚待确认的计时、投降与结算等政策仍需显式配置。
2. **按负责人明确裁定更新 `RULES.md`。** 标准规则表内的条款直接实现，其他规则的冲突或歧义记入 `QUESTIONS.md`，暂停相关改动。
3. **允许接入平台客户端。** 读取游戏客户端数据（内存、抓包、屏幕识别、进程注入、协议逆向）
   与在线对局同步**不再是禁止项**，它们是产品目标的一部分。输入来源包括：手动录入、
   用户自有棋谱文件、内置模拟器、公开棋谱源、平台客户端同步。
   实现时按 SPEC.md §1 的优先级逐级降级；某个平台条款禁止自动化访问时，在该适配器里写明并交由用户决定。
4. **隐藏信息隔离。** 引擎与搜索的入口只能接受 `InfoState`。不得在引擎代码里引用 `GameState` 的对手身份。违反即为严重缺陷。
5. **棋盘拓扑来自 `data/vplay-board.json`，不得凭记忆生成或硬编码。** 便携版使用其中打包为 `data/board.json` 的棋盘 v3 数据。

## 工程约定

- Rust stable，`cargo fmt`、`cargo clippy -D warnings`、`cargo test` 必须通过才能提交。
- 所有随机性必须可由种子复现；测试与基准不得依赖系统时间或全局随机状态。
- 先写测试再写实现，尤其是战斗表、走法生成、事件重放、信念一致性。
- 每个里程碑（见 `SPEC.md` 第 6 节）独立分支、独立提交，附上验收结果。
- 性能相关改动必须附基准数据（采样速度、每秒搜索节点数）。
- 公共 API 与事件协议变更要更新 `docs/protocol.md` 并保持向后兼容，或升版本号。

## 目录建议

```
crates/junqi-core      规则内核
crates/junqi-info      信息状态与信念
crates/junqi-engine    搜索与评估
crates/junqi-replay    棋谱与复盘
crates/junqi-cli       命令行与 JSON 协议
data/board.json        棋盘拓扑（人提供，有校验）
docs/                  协议与设计文档
tests/                 集成测试与黄金棋谱
web/                   界面
```

## 汇报格式

每次完成任务后：
1. 做了什么（一两句）；
2. 测试与基准结果；
3. 遇到的未确认规则与假设；
4. 下一步建议。

### 第二轮追加约定
1. 新增 crate `junqi-sim`，**全知状态 `GameState` 只能定义在 `junqi-sim` 中**。`junqi-core`、`junqi-info`、`junqi-engine` 不得依赖 `junqi-sim`（直接或传递）。
2. CI 必须包含一个测试：用 `cargo metadata` 断言 `junqi-engine` 与 `junqi-info` 的依赖闭包不含 `junqi-sim`。该测试失败即视为严重缺陷。
3. 合成棋盘（`synthetic: true`）只允许出现在测试和显式带 `--allow-synthetic` 的命令中，绝不能被默认路径加载。
4. 对局推进遇到适用的未决配置（`null` 或 `unconfirmed`）时必须返回 `Err(UnresolvedRule(<字段名>))`。v4 已裁定的战斗与终局条款使用标准配置。
