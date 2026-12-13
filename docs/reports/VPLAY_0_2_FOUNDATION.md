# V-Play 0.2 A1–A3：可见输入、验证路径与规则领域验收

日期2026-11-11。独立能力契约已先提交为720484b，以下实现未改变该契约、原拓扑或RULES。

- A1：全明人工观察投影到既有InfoState；手工命名空间与initial_slot=255保留未知开局来源。
  五个新用例先因接口不存在报红，再实现通过；原事件投影、信念与依赖闭包检查保留。
  未知存活身份拒绝；手工来源不能进入暗棋布阵采样器。
- A3：generate_moves_with_paths与原generate_moves共用遍历；保留全部原始铁路路径节点，
  不把控制点或12个路径点变成落点。五个新增用例覆盖原集合一致、四弧线、工兵、阻挡与终点吃子。
- A2：sim侧OpenDomain只读InfoState，推进仍用原战斗表及共享contact_deaths；不回读会话。
  七个新增用例确认同级、司令死亡、吃旗和已判负边界继续UnresolvedRule，即便旧实验bool有值。
  play侧另有四个实际129配置对拍用例，覆盖十固定局面及Q59后铁、support、弧线和中间阻挡。

检查：cargo fmt --all -- --check、cargo clippy --workspace --all-targets --locked -- -D warnings、
cargo test --workspace --locked通过；原严格JGS审计仍退出1，严格前缀21/72/29保持，不改预期。
这些通过说明领域一致性，不等于QQ规则或玩家棋力验收通过。

## 真实单线程领域微基准

命令：cargo run --release --locked -p junqi-play --example domain_bench。
输入为冻结F02和种子20261108的标准100子布阵；每项固定1000次，预热10次，无系统时间控制样本量。
原始JSON保存在outputs/99_临时测试/vplay-0.2/DOMAIN_MICROBENCH.json，后续完整交付随包附带。

| 输入 | canonical actions | 确定战果推进 | 四席mobility |
|---|---:|---:|---:|
| F02六子 | 4.682微秒/次 | 4.518微秒/次 | 9.347微秒/次 |
| 标准100子 | 13.81微秒/次 | 14.67微秒/次 | 34.56微秒/次 |

这里的调用次数是领域操作，不是搜索节点或搜索NPS。mobility每次真实生成四席走法。
见证路径有额外内存/遍历成本，原无路径API不分配路径向量；本表不能用来承诺整个引擎性能。
