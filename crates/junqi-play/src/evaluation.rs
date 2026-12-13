use crate::{invalid, App};
use junqi_core::RuleError;
use junqi_engine::situation::{self, PositionBreakdown};
use serde_json::{json, Value};

impl App {
    pub fn evaluation(&self) -> Result<Value, RuleError> {
        if self.session.is_none() && self.study.is_none() {
            return Ok(json!({"revision": self.revision, "evaluation": null}));
        }
        let (board, landing) = self.study_board()?;
        let evaluation = if let Some(perspective) = self.dark.perspective {
            let dark = self.dark_information(perspective)?;
            let sampled =
                situation::estimate(board, landing, dark.rules, &dark.info, &dark.constraints)?;
            let mut evaluation = summary("dark", sampled.breakdown);
            evaluation["samples"] = json!(sampled.samples);
            evaluation["range"] = json!(sampled.range);
            evaluation["partial_snapshot"] = json!(sampled.partial_snapshot);
            evaluation["effective_samples"] = json!(sampled.effective_samples);
            evaluation
        } else {
            let (_, rules, info) = self.open_context(0)?;
            summary("open", situation::evaluate(board, landing, rules, &info)?)
        };
        Ok(json!({"revision": self.revision, "evaluation": evaluation}))
    }

    pub(crate) fn open_evaluation_at(&self, cursor: usize) -> Result<Value, RuleError> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| invalid("请先开始棋局"))?;
        let landing = self
            .landing
            .as_ref()
            .ok_or_else(|| invalid("缺少已批准落子棋位"))?;
        let (board, rules, info) = Self::open_session_context_at(session, cursor, 0)?;
        Ok(summary(
            "open",
            situation::evaluate(board, landing, rules, &info)?,
        ))
    }
}

fn summary(mode: &'static str, breakdown: PositionBreakdown) -> Value {
    let leading_team = match breakdown.total.signum() {
        1 => Some(0),
        -1 => Some(1),
        _ => None,
    };
    json!({"mode":mode, "score":breakdown.total, "leading_team":leading_team, "breakdown":breakdown})
}
