board.json现为负责人批准的报告v2/参考实现及新增弧线拓扑：145点，324公路边，104铁路边，
20交叉口。由tools/build_reported_board.py复现，board.evidence.json保留逐项来源。
未观测来源report_only，参考实现相对报告多出的8条铁路连接reference_only。
新增4条弧线标user_ruling，rail_through中的弧线端口续行标user_ruling_derived。
普通子只走显式直线/弧线续行；原先20个交叉口的任意直角转弯已删除。

replay2记录14已回归通过；后续裁定#35同尽清空弧线、#37守胜，连续占位回归通过。
b1战果编码仅为实验假设，初始布阵棋种在#35/#68/#78与战果冲突，正式解码继续停止。
旧100边10万局成绩只属于旧模型，不能自动移用到104边；当前验收见docs/validation.md。
“validate-board成功”只表示结构校验，不表示已通过真实棋谱。不得据此宣称真实QQ规则正确。
真实走法/解码/引擎后续放行状态见docs/ROADMAP.md，RULES.md原件未改。
