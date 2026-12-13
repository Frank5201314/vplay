# Protocol v1

## V-Play 0.1.1 显示配置（P1，裁定待定时不可用于开局）

独立data/board-layout.json的129个positions与16个internal_nodes须完整覆盖源145节点，
每项记录原始ID、显示坐标/角色/阵地/方向与落子资格。VisualLayout.validate_inventory检查
唯一映射、牌块重叠、方向、源图一致性与边引用；validate_for_play在裁定或内部点落子资格
未决时返回UnresolvedRule，不以数量检查通过冒充真实棋盘验收。
source_fingerprint_fnv64为排序JSON的FNV一致性校验，不是密码学签名。原board/RULES不改。

用户已批准129可落子、12铁路路径点、4旧扩展点及停用8铁路的V-Play专用实验配置。
VisualLayout.runtime_board派生运行图；PlaySession.with_policy在sim强制落子资格；
load_with_policy兼容合法v1并完整重放，v2保存play_profile。详见vplay-profile.md；事件v1不变。

0.1.1生产界面仅使用Rust Drawing导出的可见端点及source_edges链；每条铁路都对应运行图中真实边，
全部运行铁路必须被唯一覆盖。路径点合并为轨道几何，不生成可点击棋位；SVG弧线控制点没有节点ID。
主程序须同时加载源board和独立layout，不回退。旧App::new仅保留既有API兼容；程序入口使用with_layout。

0.1.1新版浏览器验收脚本为vplay/tests/acceptance_011.cjs；旧0.1脚本保留其145点基线断言，
不把旧版断言改为129来冒充通过。新版包含独立进程重新启动后加载同一JSON文件的实际步骤。

## V-Evidence 人工观察格式（独立版本1，非对局事件）

独立离线查看器只读R3A证据；人工观察导出为document_type=manual_evidence，
schema见manual-evidence.schema.json。不修改v1事件或原JGS/布阵/实验轨迹。
样本SHA-256、工作映射、记录索引/偏移/原字节及token锚点必须与当前证据匹配；
导入全部验证后才载入，不匹配则隔离。ID唯一，记录最多1000条，文本字段最多10000字符。
导入文件上限2MB。schema之外的跨字段约束由查看器验证，不把未复核记录改为confirmed。
origin=user_reported、review_status=pending_review固定；观察者、时间、来源由用户填写或留空。
备注仅纯文本显示，不改变战果、严格审计或原始棋种；浏览器显式下载独立JSON才另存。

## R3A 已完成的接口衔接

crate发布版本0.2；事件仍为v1。BoardNode新增可选rail_turns及129/145双profile，
详见board-schema.md。generate_moves按显式arc边/旧式分类处理allow_multiple_arcs，
同一弧线边的进入/离开不重复计数；普通直角弯不属于弧线。
arc_continues_straight=false遇弧线续行返回Unsupported，替代行为仍待定义。
模拟器新增 `--board <path>`：真实数据不要求allow-synthetic；测试合成数据仍要求。
145点报告profile在显式assume-provisional下采用allow_multiple_arcs=false并打印假设。
这只限定已知走法子集，未确认“QQ不允许多弧线”。
104铁路模型已解决replay2记录14；其余真实棋谱/战斗状态验收未通过，
未新增真实JGS事件解码或引擎建议接口。Python派生参考默认统一校验移动与吃子路径，
--legacy-compat仅作旧缺陷基线对照，不是最终解码器。
另有显式--experimental-b1-outcomes的证据工具：低两位战果是未定稿假设，
formal_acceptance恒为false，遇首个f5停止；不接入Rust导入器、不生成v1事件流。
原始棋种与战果的三处矛盾保持未决，旧“#15司令”断言不再作为候选硬约束。

第二轮逐项增加拓扑无关接口；搜索与界面仍未实现。

`movegen::{MoverClass,Occupant,Occupancy,Move,MoveKind,generate_moves}` 不读取身份，
返回 `Result<Vec<Move>,RuleError>`。RuleError 区分 UnresolvedRule、Unsupported、Invalid。
rail_through权威地描述续行；R3A增加上述单弧线计数，R2原数据保持兼容。

## 第二轮事件与状态（protocol_version: 1）

事件是严格拒绝未知键的 tagged enum，JSON Lines 每行一个记录，例如：
`{"protocol_version":1,"type":"move","seat":0,"from":4,"to":5}`。
setup/battle/flag_captured/commander_died/flag_revealed/defeated/timeout/surrender/
game_over 字段见 `junqi-core::event::Event`；battle 的 attacker/defender 可为 null。
`from_json_lines`/`to_json_lines` 验证版本和座位。

`junqi-sim::GameState::{new,setup,legal_moves,apply_move,apply_timeout,apply_surrender,
apply_event,replay,hash,recompute_hash,score_steps}` 是全知 API，仅供模拟/导入。
动作先在独立 position 中计算，失败不改变状态/日志。setup 四席各一次。
move（空目标）或 battle（占用目标）是主记录，随后由状态机生成死亡、亮旗、
判负、结束记录；apply_event 用 pending 队列核验这些派生记录，不二次执行。
乱序、缺失派生事件、伪造战果均拒绝。null 身份通过初始全知布局重新计算。

哈希使用固定 SplitMix64 派生的 Zobrist 键，提交时 XOR 改变的token和元数据，
覆盖棋子位置/身份/移动/HQ/死亡/公开范围、回合、计数、判负与结束状态；
棋盘与规则指纹为固定基项。无系统随机种子。完整重算独立于增量更新。

`RulesConfig::provisional_v1()` 必须由调用者显式选用；`assumptions()` 返回
字段/值/条款列表。`fully_resolved_for_tests()` 仅 test/test-util 存在。
新字段 `surrender_outcome` 缺省 null，投降主记录在未确认时返回 UnresolvedRule。
原34字段 JSON兼容；旧文档中的字段数以当前struct为准（现35）。

## 信息状态与隔离（R2 T4）

`junqi-info::InfoState { viewer, own, opponents, defeated }` 只含可见棋子观察；
own使用KnownToken，其他三席全部使用OppToken（即使盟友已知）。OppToken只有
`known: Option<Piece>`，不存在隐藏身份。已阵亡token保留，用于数量约束。
此接口当前是棋子信息投影，不包含回合计数/搜索状态。

`InfoState::{new,apply_event,from_events}` 独立消费事件；
`GameState::project(seat,&rules)` 从全知状态过滤投影。两条路径逐字段测试一致。
token_id固定为seat*30+initial_slot。battle暴露在移动/死亡之前定位token。
defeated新增可省略的 `revealed:[{token_id,piece}]`（缺省空），使允许公开判负身份
的配置能经事件重建；稳定ID可区分死在同一节点的多个棋子。

依赖闭包隔离测试调用真实cargo metadata，同时检查core/info/engine不依赖sim；
compile_fail文档测试验证OppToken无隐藏身份、info不导出GameState。

## 布阵随机生成（R2 T5）

放在core：生成器只依赖Layout/规则，不需要全知状态，保持依赖方向。
`random_layout(&mut ChaCha8Rng)` 使用默认规则；
`random_layout_with_rules(rng,&rules,&LayoutStyle)` 返回Result。
Style的旗位偏好/前排偏好为扩展占位，当前非默认值返回Unsupported。
按旗位、雷的等概率子集、炸的等概率子集、其余多重集合洗牌生成。
每个阶段的候选数量与前一阶段具体选择无关，所以对当前规则开关下的合法
不同布阵精确均匀。无合法占位时返回错误，不循环拒绝采样。
10000种子均合法且重复一致；粗检各格各棋种频数对照解析边缘概率，
阈值为7个二项分布标准差+8次，仅检查明显偏差，不代替随机性证明。

## 信念采样（R2 T6）

`belief::BeliefSampler::new(&InfoState,&RulesConfig)` 验证三席各25个持久token，
包括已阵亡者；已知身份扣减容量，未知阵亡身份继续参与分配。
`sample(&mut ChaCha8Rng,&OpponentModel)` 返回
`Determinization { assignment:Vec<(token_id,Piece)>, log_weight:f64 }`。
`is_consistent(info,rules,&world)` 独立检查完整ID、身份数量、初始位置、移动记录与已知身份。

算法为确定性MRV顺序 + 对剩余域并集的精确Hall容量检查。每步从所有仍可完成的
棋种中等概率选一个，无整世界拒绝。提议概率 q=各步1/候选数的乘积；
并非精确均匀世界采样。`log_weight=-log(q)+model.log_likelihood(...)`，
其目标是均匀合法世界先验乘行为似然（未归一化）。估计分布须用归一化重要性
权重，不能直接把样本频数当均匀概率。每个合法世界都有正提议概率。
UniformModel似然恒0。小局面穷举6种完整分配、20000次采样，逐项加权频率
绝对误差须<0.015，并刻意检验提议权重不同。
速度复现：`cargo run --release -p junqi-sim --example belief_bench -- --allow-synthetic --assume-provisional`。

## 随机模拟与验收（R2 T7）

`junqi simulate --games N --seed S --allow-synthetic --assume-provisional`
只在同时给出两个显式开关时加载压力图、启用预设。stderr打印假设JSON，
stdout输出SimulationSummary（局数、线程数、平均步数、结局、违例数和耗时）。
任何违例退出1。`run_simulation` 是对应库API；`run_simulation_with_workers`
可指定线程数以核对复现性。每局seed相同、ChaCha stream=局号；线程数不改变结果。
默认最多8个工作线程，不依赖全局随机源。

每步检查独立死亡计数的守恒、每类存活数量上限、位置唯一、增量/重算哈希，
四席InfoState投影/事件归约一致；终局完整事件重放后再比哈希。
CI额外执行2000局release模拟；nightly_sim.ps1/.sh执行100000局。
合成结果只验证这些不变量，不验证QQ真实拓扑或未经确认的规则。

Board v2及三层校验见 `board-schema.md`；v1 JSON兼容读取。
文件加载 synthetic 必须显式 opt-in。CLI 验证合成数据使用
`junqi validate-board <path> --allow-synthetic`。

## Pieces and battle (T2)

`junqi-core`: `Piece`, `Piece::ALL`, `STANDARD_COUNTS`,
`Piece::standard_count()`, `RulesConfig`, `BattleResult`, and
`resolve_battle(attacker, defender, &rules)`. Piece JSON names are the full Chinese
names in RULES.md §1. Results serialize as `attacker_wins`, `defender_wins`,
`both_die`. The contact API does not validate movement, teammates, flag-capture
eligibility, game-over, or visibility. Immobile attackers are synthetic entries
only. Bomb precedence and tie behavior are documented on the function and in
QUESTIONS.md. The RulesConfig JSON gains additive fields in T3.

## Rules configuration (T3)

`RulesConfig::{from_json,to_json,validate}` return `ValidationError` on invalid
JSON, unknown fields, invalid seat/team mappings or nonpositive deadlines.
Partial JSON loads documented defaults. Direct serde deserialization only reads
data: callers using serde directly must also call `validate()`.

All 35 fields and their RULES.md section references are documented in
`crates/junqi-core/src/rules.rs`; pending choices/defaults are listed individually
in QUESTIONS.md. `null` and `unconfirmed` mean unresolved, not an implicit false.
The `TurnDirection`, `StepCounting`, `RevealScope`, `RailBlockers`, `TeamVictory`,
`TimeoutCounting`, `SetupTimeoutAction` enums serialize with snake_case names.
Team labels must be two 0s and two 1s. The default `[0,1,0,1]` is provisional.

## Board (T4)

`Board`, `BoardNode`, `NodeKind`, `RailEdge` implement serde. Use
`Board::{from_json,load,load_default,validate}` for structural checks, returning
`ValidationError`. `load_default()` reads `data/board.json` relative to the current
directory and never generates a fallback. See `board-schema.md` for schema v2
and backward-compatible v1 loading. `validate()` checks standard counts;
`validate_structure()` is the small-graph layer, `validate_for_play()` also checks slots.

## Layout (T5)

`Layout { cells: [Option<Piece>; 30] }` serializes directly as an array of 30
Chinese piece names or null. `Layout::validate()` applies defaults;
`validate_with_rules(&RulesConfig)` honors the two sample-derived setup switches.
Both return `ValidationError`. Counts are always exact. `CAMP_INDICES` and
`HEADQUARTERS_INDICES` are local layout indices, not physical board nodes.
They come only from the supplied format notes, not an inferred topology.

## Offline JGS layout import (T6)

`junqi-replay::{parse_jgs(&[u8]),load_jgs(path)}` return
`Result<ImportedJgs,JgsError>`. Errors distinguish short files, magic, stored seat
IDs, unknown piece codes, illegal layouts, and IO. `ImportedJgs` has exactly
four `ImportedSeat { seat, nickname, layout }` records and `raw_unknown`.

`raw_unknown.bytes_10_20` is the global header. `seat_blocks[0..4]` each preserve
`bytes_0_12`, `bytes_16_20`, `nickname_bytes_20_40`, `bytes_70_88` (relative
offsets). `bytes_372_end` is the entire suffix. Strings contain lowercase hex,
without separators. No metadata semantics or move records are inferred.

Nicknames use strict encoding_rs GBK up to the first NUL; failed decoding yields
`hex:<visible bytes>`. Full 20-byte fields, including padding, always survive in
raw_unknown. The supported profile needs at least 430 bytes; larger suffixes
are opaque, while every shorter prefix is rejected. See QUESTIONS.md for limits.

## CLI (T7)

`junqi import-jgs <file>` prints `ImportedJgs` as pretty JSON.
`junqi validate-board <path>` prints `{"valid":true,"nodes":129,"synthetic":...}`
after structural validation. Help/version and successful operations exit 0.
Data/IO failures exit 1 with context on stderr, malformed arguments exit 2 with
usage. Validation finishes before success output starts. Native path arguments
use `OsString`, including Chinese paths; no UTF-8 conversion of paths is required.

事件字段示例（各行仅展示schema，彼此不组成一局可重放的棋谱）：

```jsonl
{"protocol_version":1,"type":"battle","attacker_seat":0,"from":4,"to":5,"attacker":null,"defender":null,"result":"both_die","revealed":[]}
{"protocol_version":1,"type":"flag_captured","seat":1}
{"protocol_version":1,"type":"commander_died","seat":1}
{"protocol_version":1,"type":"flag_revealed","seat":1,"node":56}
{"protocol_version":1,"type":"defeated","seat":1,"reason":"timeout","revealed":[{"token_id":30,"piece":"工兵"}]}
{"protocol_version":1,"type":"timeout","seat":1}
{"protocol_version":1,"type":"surrender","seat":0}
{"protocol_version":1,"type":"game_over","winner_team":null,"reason":"no_capture"}
```

setup 的 layout 是已定义的30格数组。v1首次实现事件协议；后续若删除字段、
改动现有字段语义，必须升版本，而不是让严格读取器静默兼容。
# V-Play 0.1 人工局面 API（独立入口）

`junqi-sim::ManualPosition::new(board, Vec<PlacedPiece>)`仅接收手工指定的明棋身份。
检查真实图、节点、座位、重复占位和每方库存上限。允许未摆满和行营残局占位，不声称是合法初始布阵。
全知局面保留在junqi-sim；未修改既有事件v1和InfoState协议。

`legal_moves`直接调用core生成器并检查军旗前置条件。`apply`复用core战斗表，
事务性处理死亡、显式司令亮旗标记和军旗失去后的配置效果；需要null字段时返回UnresolvedRule且局面不变。
该入口无自动行棋顺序、无棋可走判负、计时、70步判和或队伍终局判定；这些未执行的对局级规则在界面说明，
不把自由选行动方的人工测试局面称为正式对局。亮明模式不使用隐藏身份可见性策略。

`PlaySession`维护初始人工局面、动作事务和回放游标；seek供撤销/重做/逐步复盘共用。
撤销后新走棋截断原未来分支；reset恢复初始局面并清空历史。
独立JSON：format=junqi-vplay、schema_version=1、mode=manual_open_test、experimental_rules_accepted=true、
board（与本机原图逐字段一致）、完整rules、initial_pieces（node/seat/piece）、actions（seat/from/to）、cursor。
load_json检查4MB/10000步上限，从初态完整重放，包括游标之后的历史；不信任缓存战果。
任一步非法即返回错误，调用者保留原会话。此存档不是JGS或事件v1。

## V-Play 棋盘 v3 与复盘存档

新版便携版导出 `format` 为 `junqi-vplay` 的存档。`save_version` 表示复盘格式，当前为 3。
`board_version` 表示棋盘数据版本，与嵌入的 `board.board_version` 一致。新版继续保存
`mode`、`experimental_rules_accepted`、`play_profile`、`rules`、`initial_pieces`、`actions` 和 `cursor`。

读取新版时校验两个版本、运行配置及嵌入棋盘与本机棋盘的一致性。旧档使用 `schema_version`
1 或 2，须嵌入匹配的原始棋盘，版本 2 须匹配运行配置。转换保留原节点编号、规则、动作和游标，
在当前棋盘上重放全部历史，包括游标之后的动作。全部通过后才替换当前会话，再次导出使用新版字段。

## V-Play 0.1 本机界面传输

新增应用crate junqi-play，只依赖core/sim，静态界面位于独立vplay/web，原V-Evidence不变。
仅绑定127.0.0.1随机端口；读取随程序data/board.json或显式--board路径，无内置替代图。
GET /提供静态页面；GET /api/state、/api/save及POST /api/command须携带进程随机令牌X-VPlay-Token。
Host必须匹配本机实际端口，外部Origin拒绝；CSP限制为本源，响应no-store，无文件系统写入接口。
POST为JSON，上限4MB。命令new/play/seek/reset/load含revision，过期版本拒绝；成功后revision递增。
只读命令check_position/validate_opening/legal不改变局面。new要求accepted=true；load验证存档实验同意标记。
加载先构建完整新会话，成功才替换旧会话。库存和合法布阵均委托Rust；前端只显示、选择节点和下载文件。
界面当前支持0/2对家、全子阻挡、禁止吃队友和弧线连续的显式实验策略；不支持的相反策略拒绝。

## V-Play 单席布阵模板

棋盘 v3 提供两个只读命令，均可省略 `revision`。

- `export_opening_template` 接受 `seat` 和草稿 `pieces`，返回 `{template}`。所选座位须通过完整 25 子布阵校验。
- `import_opening_template` 接受目标 `seat` 和模板对象 `template`，返回该座位的 `{pieces}`。客户端合并草稿后可用 `check_position` 校验重叠和库存。

独立模板记录 `format`（`junqi-vplay-opening`）、`template_version`（1）、`board_version`、`source_seat`（0–3）及 `slots`。`slots` 按来源座位的原始 `layout_slot` 0–29 排列，每格为标准棋种名或 `null`。东、北与西、南之间导入时按行翻转列序，保留玩家视角下的摆法。来源布局和映射后布局均按当前棋盘的布阵限制校验。

## V-Play 直播跟随

`live_start` 和 `live_update` 接受当前 `revision` 以及 `feed` 对象。`feed` 记录 `format`（`junqi-vplay-live`）、`live_version`（1）、非空 `game_id`、不超过 `9007199254740991` 的非负整数 `sequence`、`active_seat`（0–3 或 `null`）、可选 `turn_order`（0–3 各出现一次的四席循环顺序），以及 `save`（完整明棋复盘对象）。应用使用棋盘 v3 校验并完整重放存档，定位到最新一步。

更新须使用同一棋局、同一初始布阵和规则，并保持已接受的走棋历史为前缀。相同序号和内容的更新直接返回当前状态。较旧或冲突的更新返回错误。接受新快照会使先前的分析失效。

状态字段 `live` 为 `null` 或 `{game_id, sequence, active_seat, following_latest}`。存在 `turn_order` 时，以座位 0 开头返回同一循环。跟随期间可以查询走法、分析和导出复盘。`live_pause` 保留当前游标并允许 `seek`。`live_resume` 跳到最新走法。跟随最新时，着法、行动座位或行动循环的改变会使旧分析失效。序号变化且棋谱和行动信息相同的心跳保留当前分析。`new`、`load`、`play` 和 `reset` 须在停止跟随后执行。`live_stop` 接受当前 `revision` 并恢复此前的本地棋局和游标。命令接收已取得的快照对象，网络请求由浏览器执行。

## V-Play 0.2 全明手工投影（新增来源，不改事件v1）

2026-11-11用户批准25152d1，仅放行全明限深分析。`junqi_info::open::manual_open_info`
接收手工可见观察，生成既有`InfoState`；己方身份在KnownToken，其余席仅用OppToken.known。
所有存活身份须已知。手工token ID命名空间为`0x8000 + seat*256 + 初始快照内稳定序号`，
`initial_slot=255`明确表示QQ开局来源未知，不能解释为真实布阵格。分配只做一次，移动保留ID。
这是独立manual_v2来源约定，不改变旧v1 token/事件；布阵信念采样显式拒绝手工命名空间。
`moved=false`只表示手工快照建立后未观察移动，不承诺此前历史。当前HQ占位由传入棋盘确认。
`validate_open_info`检查座位/来源/唯一标识/占位/库存/全明；未知已阵亡身份不需要猜测。

## V-Play 0.2 Rust验证路径（新增API）

`junqi_core::movegen::generate_moves_with_paths`返回`VerifiedMove{action:Move,path:Vec<u16>}`。
旧`generate_moves`仍返回原Move集合；两者共用遍历和合法性判定。路径含原始节点序列和铁路中间点，
不是新增可落子位置。多条可行路线保留确定性首条见证，不能冒称历史实际路线。
V-Play分析领域只保留129个批准落点作为终点，同起终点的道路/铁路选择规范化为一条推荐，
相邻道路优先；铁路机动统计仍单独使用实际铁路走法，不能因去重丢掉铁路属性。

## V-Play 0.2 本机只读分析协议（analysis_version=1）

沿用原本机Origin/Host/X-VPlay-Token与revision约束；新增分析接口不对外网监听。
`POST /api/command`增加`analysis_start`：显式root_seat、四席排列order、max_depth(1..10)、
node_budget(1..5000000，界面默认20000)。缺少order拒绝，不采用RulesConfig中未确认的回合方向。
启动只取当前可见快照，不改棋局revision/历史；`analysis_stop`取消当前任务，同样不改棋局。
`GET /api/analysis`取实际工作线程状态；`GET /api/analysis/fixtures`提供独立人工固定局面供手动载入。
棋局变化使旧任务取消并失效；旧revision建议不可继续作用于新棋盘。
`analysis_preview` 接受当前 `revision`、分析任务 `id`、已完成 `depth` 以及候选的 `from` 和 `to`。
返回 `frames`，包含初始局面和每手经 Rust 验证重放后的棋子位置、走法与子力变化。
请求与任务、局面或深度不匹配时返回错误。
分析可传 configured_contacts: true，明确采用当前棋局设置中的同级、司令亮旗选项。可同时传 commander_reveals 布尔值，覆盖本次试算的司令亮旗选择。吃旗和无棋可走继续沿用原规则边界。预览采用与对应分析相同的设置。
逐手分析可在 analysis_start 提交 reuse: true。只有同一明牌快照、规则、行动方、循环顺序、目标深度和预算才复用。复用完成结果时，以新 revision 和任务 id 返回并标记 cached。`analysis_stop` 可带任务 `id`，延迟的停止请求只作用于对应任务。

结果含analysis_version、id、revision、parameters、status、elapsed_ms、completed_depth、working_depth、
stats、candidates、blocked、coverage及stop_reason。elapsed_ms来自Rust单调时钟，UI不假增节点或深度。
stats.search_nodes只计实际进入minimax的访问，迭代重复访问也计；另列leaf_evaluations、generated_moves、
cutoffs、blocked_branches、domain_transitions、feature_movegen_calls，不能把额外领域计算隐去。
深算 stats 增加 transposition_hits（重复局面命中）、transposition_cutoffs（据可靠上下界剪枝）。固定局面接口新增单独的 deep_example（D10），原 fixtures 数组保持兼容。
每条candidate含action(seat/from/to/kind/path)、score、breakdown(material/rail_mobility/cooperation/camps/total)、
immediate_gain、counter_capture(searched_enemy_reply/loss)、pv(action/material_delta/losses)。
当前 `evaluation_version` 为 `open-center-pressure-v2`。`breakdown` 还可含
`tactical_pressure`（双方可获利吃子的差额评分）和 `center_control`（中央九宫的占领和可达差额评分）。
这两个分项的缺省值为 0，所有分项加总得到 `total`。旧评估仍可通过引擎库的经典分析入口复现。

### 叶子层的吃子延伸（search_version=quiescence-v1）

结果新增 `search_version`，当前为 `quiescence-v1`；`evaluation_version` 不变，旧客户端不受影响。
`stats` 新增 `quiescence_nodes`（进入吃子延伸的次数）与 `quiescence_captures`（延伸中考察的吃子着法数）。

搜索深度用尽后不再直接采用静态局面分：若该走棋方有可吃的子，引擎先把这些吃子逐一走完再评分，
因此「白吃排长」这类诱饵在 1 层就能看到对方的反吃，而不是等到第 2 层才发现。没有可吃子时沿用原来的静态评估，
安静局面不增加开销。延伸最多 4 层（`QUIESCENCE_MAX_PLIES`），吃子按收益优先、动作键次之排序，
并列时与不剪枝穷举取同一手。

判定吃子由分析领域提供：引擎领域新增 `captured_piece`，未实现该方法的领域保持原叶子语义不变。
新版以较浅完整轮次的主变化优先排序更深的合法着法。每个根候选仍独立评分。
breakdown是该根候选选出的叶局面的启发分分项；不是把本步吃子收益再重复加到叶分上。
counter_capture.loss只报告PV中本次移动棋子的实际后续损失；未搜索到敌方应手不能称无风险。

只有某深度全体根候选处理完成后才替换已发布候选；预算/取消中途的working_depth不冒充completed_depth。
未决子分支传播至根候选，不偷删未知应手后拿分；coverage区分root_total/root_evaluated/root_blocked。
有阻塞时排序仅为可核算子集，全部阻塞不输出推荐；无棋可走不虚构pass或擅自判负。
独立analysis JSON保留参数/棋盘配置/快照指纹与真实计数，不覆盖棋局存档、人工证据或JGS。

classified_depth仅表示该尝试深度的根分支已分类，不能冒充已评分深度；last_scored_depth保留历史。
所有根候选因未决规则阻塞时completed_depth=0且无建议，不恢复旧浅层推荐。
预算/取消前已经观察到的未决预览/子分支必须即时公开；中断不能丢失该证据或恢复受影响的旧建议。
旧手工棋局中allow_multiple_arcs=true不等于已确认；分析入口返回UnresolvedRule，保留原棋局，
不静默替用户关闭。用户可明确重新选取获准的仅一次弧线配置后分析，不放行多弧线搜索。
本机启动日志额外打印PROCESS_ID，仅指该服务自身，便于启动验收只清理其已记录PID；不枚举客户端进程。



## V-Play 本地 JGS 与四暗记录

以下命令沿用 /api/command 的会话 revision。影片式复盘用 seek，手数按本文件记录的实际走子计。

| 命令 | 参数 |
| --- | --- |
| import_jgs | bytes 为本地选中文件的字节数组，上限 128 KiB。name 用于显示，可选 perspective 为 0–3。打开后停在开局，以所选座位查看四暗。 |
| dark_view | perspective 为 0–3，或者 null 切到明牌。手工四暗记录固定在创建时选的视角。 |
| dark_setup | perspective、已接受的本地 rules、accepted: true、pieces。其他方的 piece 可以为 null，本方需要明确棋种。 |
| dark_record | seat、from、to、battle。battle 取 null（走空）、attacker_wins、defender_wins、both_die。实战模式只记录棋盘上确实观察到的结果。 |
| dark_mark | token_id（也支持当前 node）及 mark。mark 为 {kind: exact 或 beat, piece: 棋种名称}，传 null 清除。beat 表示高于指定军阶。 |
| dark_analyze | samples 可选 8–64，reply_seat 可选某个对手席位，target 可选 {from,to}。返回 dark_analysis、revision。 |

导入状态的 jgs 包含文件名、已解码手数、总手数、总记录数和解析停止原因。四暗投影只显示所选视角能确认的身份和当前游标前的观察；早先标记在相同 token 移动后继续有效。试算只接收 InfoState 及其约束。旧 V-Play JSON 的格式和明牌分析入口保持兼容。



## 当前形势分与反击范围

GET /api/evaluation 使用本地会话令牌。响应含 revision 和 evaluation，尚未开始或导入棋局时 evaluation 为 null。形势分以编号为 0 的队伍为正向。score 等于 breakdown.total，由子力、铁路机动、对家协同、行营控制、战术压制、中央控制、军旗防护相加。leading_team 取 0、1 或 null。该分数衡量当前局面，不使用下一行动方或候选着法。军旗防护按临近援子和当前可以确认的直接威胁算分。已判负席位的子力不计入领先。

四暗返回 mode: dark，并提供 samples、range、effective_samples 和 partial_snapshot。range 是已采样局面形势分的最小值和最大值。估计从当前视角的 InfoState 独立生成，采纳已记录战果和玩家标记。

dark_analyze 新增可选 reply_scope: all_enemies。启用时不传 reply_seat。分别计算每个活跃敌方座位各自最强的一次应手，每个样本取单次效果较强的敌方应手。返回值回显 reply_scope，旧的一手和指定应手用法保持兼容。四暗候选可附 common_reply、棋子走法端点和该反击在可评分样本中的加权出现比例。明牌 stats 中新增 prepared_transitions，统计搜索中从已验证走法清单推进的次数。推演预览仍单独验证棋步。

## V-Play 明牌残局库

`analysis_start` 可查找内置的完整限深结果。命中要求当前运行棋盘、可见 `InfoState`、规则档、显式接触与亮旗选项、行动方和顺序、深度及预算完全匹配。命中结果直接返回 `completed`，可复盘预览并随会话变化失效。`tablebase` 记录 `version`、`source`、`profile` 与 `precomputed_stats`。`stats` 继续记录本次实际搜索工作，因此命中时为零。未命中按原搜索流程执行。

可传 `use_tablebase: false` 强制直接搜索，适用于测试和性能对照。首版索引覆盖已收录的最多 8 子局面、深度 1–4 和 20,000 主节点档。

## 标准规则明牌分析

`analysis_start` 可选 `rules_profile: "standard"`。标准档按 `RULES.md` v4 裁定同级、扛旗、亮旗、败方清盘、无棋可走和连续无吃子。调用可给出 `root_seat`，也可沿用当前棋谱的行动方。算法按东、北、西、南轮转，在败方出局后跳过该席位。实际行动方见 `parameters.root_seat`，请求起始席位见 `requested_root_seat`。

标准档默认目标深度为 4，时间上限为 5,000 毫秒，另有 500 万主节点上限。`max_depth`、`time_ms`、`node_budget` 可显式覆盖；`time_ms` 为正整数。到时返回 `time_exhausted` 和最后完整深度的候选。限时标准档先完成一轮不含延伸的逐着评分，再尝试含延伸的推演。终局可直接返回 `completed` 与裁定结果，此时没有可走候选。`initial_quiet_plies` 是当前游标之前连续无吃子的着数。变招预览按同一规则重放。

已有调用若继续提供 `order` 或 `node_budget` 且省略 `rules_profile`，沿用旧分析档。也可显式指定 `rules_profile: "legacy"`。旧实验配置、已存在的残局库结果及固定节点复验继续使用旧档。

## V-Play 本机练习

以下命令使用本机会话 `revision`。`quick_start` 和 `fork_game` 接受 `human_seat`、`mode`（`open` 或 `dark`）和可选的无符号整数 `seed`。`fork_game` 额外接受 `at`（`opening` 或 `cursor`）。

| 命令 | 行为 |
| --- | --- |
| `quick_start` | 随机生成四家合法布阵，从玩家席位开始一盘练习。 |
| `fork_game` | 以完整棋谱的布阵或当前局面开分支，保存源会话及原游标。 |
| `restore_replay` | 恢复分支前的会话、本方视角和游标。 |
| `computer_play` | 使用 `from` 和 `to` 在玩家回合执行一次合法落子。 |
| `computer_step` | 在最新局面的电脑回合执行一手。 |
| `computer_undo` | 回到玩家上一次落子之前。后续记录可继续查看，直到在该处改走。 |

状态中 `computer` 包含当前行动方、本方座位、轮转顺序、复盘和悔棋状态及终局结果。`branch` 包含分支起点。暗棋计算从该席位的可见信息、战果及标记生成。版本化棋谱保留练习首动方（`practice_first_seat`）和分支开局时的出局位掩码（`initial_defeated`）。普通旧档可以省略这两项。

### 变例树

`fork_game` 从当前查看的棋局分叉。`restore_replay` 返回父线在分叉前的游标，已走过的分支仍可切换。`branch_switch` 与 `branch_delete` 使用本机会话 `revision` 和整数 `id`。删除覆盖所选的整条子树。当前线和它的祖先需切换到其他线后才可删除。

`variation_tree` 包含 `active_id`、`can_save` 与 `nodes`。节点字段为 `id`、`parent_id`、`source_cursor`、`at`、`cursor`、`length`。主线编号是 0。单线棋谱与直播跟随时该字段为 null。`branch` 继续返回当前线原有的分叉信息。

多线棋谱通过「保存变例树」导出独立 `junqi-vplay-variations` JSON（`tree_version: 1`、`board_version: 3`）。各线分别保存棋谱及游标，导入 JGS 的源线保留原录像字节。最多 32 条线，文件不超过 3 MiB。进行中的四暗练习及其封存身份只能在内存中切换。单线保存沿用 v1、v2、v3 的兼容读取路径。

## V-Play 私有网络房间

桌面通过本机令牌访问 `/api/lan-room` 创建和关闭房间，或将受限操作转给指定私有 IPv4 的房间监听器。房间为两人分队或四人分席分发独立邀请凭证。桌面启动地址及本机会话令牌保留在房主设备上。房间服务独立维护走子、邀请和会话版本。

有效邀请可读取房间状态、发起独立复盘或分析，落子还需校验本凭证的席位、行动方、房间版本和走法。所有邀请席位确认后才撤回最新一手。每位玩家的复盘游标和分析结果由各自的请求控制，状态中的 `evaluation` 对应该请求的 `cursor`。公开棋谱跟随使用原有直播协议。
