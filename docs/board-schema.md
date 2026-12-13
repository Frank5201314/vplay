# board.json schema v2（兼容 v1）

## R3A 报告拓扑profile（crate 0.2）

data/board.json采用用户批准的145点/324公路/104铁路（含4条弧线）/20交叉口模型；
来源在board.evidence.json，未观测边/续行report_only，额外8条邻接reference_only。
四条弧线来源user_ruling，其两端外边线续行user_ruling_derived，具体表见材料中的ARC_RULING.md。
记录14路径已通过回归，35/37占位已由b1实验支持；初始棋种可信度仍未解决，正式解码未通过。
标准校验兼容旧129点/9无所属点，以及schema2的145点/25无所属中心和环线点。

节点新增可选rail_turns：null/缺省表示分类未知；[]表示该节点没有转弯续行；
非空项必须是rail_through的无重复子集。普通子在allow_multiple_arcs=false时
最多消费一条arc=true边或一个旧式虚拟弧线续行；若续行已关联显式弧线边，
不重复计数。当前104边数据的rail_turns为空分类表，弧线由边标记和端口续行表达，
普通交叉口只保留直线续行。arc_continues_straight=false的替代语义尚未定义，
遇到该类续行返回Unsupported，不自行推断为禁止弧线或必须停在弧线末端。
工兵忽略分类。运行代码不使用坐标判断方向；旧R2数据仍可按原配置加载。
该Rust结构扩展在0.2发布；事件协议版本仍是1。

规范化棋盘座位暂定R=0/T=1/L=2/B=3、未镜像slot；这只是内部坐标约定。
导入每局必须另外解出原文件座位旋转/镜像，不能把此约定冒充已解码结果。

## 第二轮：兼容 v1 的 v2

`schema_version` 接受1/2。节点新增 `layout_slot: 0..29|null` 和
`rail_through: [[from,to],...]`；缺省分别为 null/空数组，v1 可原样读取。
例如 `{"id":1,"x":0,"y":0,"kind":"station","seat":0,"layout_slot":0,
"roads":[],"rails":[{"to":2,"arc":false},{"to":3,"arc":true}],"rail_through":[[2,3],[3,2]]}`。

`rail_through` 是有向的铁路续行关系；from/to 必须是本节点的不同铁路邻居，
不重复。不依据坐标或 arc 判断走法；反向续行要另列，工兵忽略此表。
结构层禁止 `[from,from]`，因此本轮不支持原路掉头。

`validate_structure()` 可检查小型合成图；`validate_standard()` 叠加原计数；
`validate_for_play()` 再要求每方 slot 0..29 恰好一次，行营slot=6/8/12/16/18，
司令部slot=26/28，其余兵站。`validate()` 兼容别名仍检查 standard。
`Board::load` 和 `load_default` 禁止 synthetic；显式 `load_with_options(path,true)`
供测试与带 `--allow-synthetic` 的命令调用。`from_json` 是内存数据校验入口。

`synthetic_moves_v2.json` 是手写小图，刻意使用不规则坐标；
`synthetic_play_v2.json` 是对旧合成编号数据的机械扩展，各席同slot相连、局部环与
中心小环组成压力图。它不代表任何真实军棋拓扑，只供状态机验收。

R2没有创建真实数据；R3A已按负责人批准的报告/参考规范生成 `data/board.json`，
当前实走冲突与来源限制见上方R3A章节。

下方保留v1字段示例；v2额外语义已在上文说明。任何例子都不能替代负责人
提供的真实拓扑和每节点rail_through核对。

```json
{
  "schema_version": 1,
  "synthetic": false,
  "nodes": [
    {"id": 0, "x": 0, "y": 0, "kind": "station", "seat": null,
     "roads": [], "rails": [{"to": 1, "arc": true}]}
  ]
}
```

以上仅展示字段，单节点示例不构成合法棋盘。节点 id 为 u16，允许不连续；
坐标 x/y 为 i32，须唯一，坐标单位由数据提供方自行选定。`kind` 为
`station`（兵站）/`camp`（行营）/`headquarters`（司令部），`seat` 为
0..3，中心点为 null。`roads` 与 `rails` 缺省为空。公路/铁路均按双向邻接
显式列出；铁路反向边须含相同 arc 标记。相同两点可同时有公路和铁路。
arc字段标记显式曲线边并参与次数限制；运行时以rail_through/rail_turns判断续行，不作几何推断。

旧v1校验：129 点；各座位 23 兵站、5 行营、2 司令部；9 个无所属兵站；
id/坐标不重复；邻接引用存在；无自环/重复边；道路及铁路/弧线标记对称。
中心点为兵站是本 schema 对“三类节点、20 行营、8 司令部”的表达，仍须
与负责人提供的真实图逐项核对。

`tests/fixtures/synthetic_board_valid.json` 是手写的最小结构样例：129 个
标号点摆在一条线上，仅 1 条公路与 2 条铁路（各列双向），无实际棋盘含义。
其余非法情况由手写小样例和测试内对合法样例的独立变异覆盖。
不会检查连通性、边方向或真实布局，不能把该合成数据用于行棋。
