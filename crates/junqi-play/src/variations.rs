use crate::{
    computer_game::ComputerGame,
    dark::{DarkView, StoredMark},
    invalid, number,
    study::Study,
    App,
};
use junqi_core::RuleError;
use junqi_sim::PlaySession;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) const VARIATION_FORMAT: &str = "junqi-vplay-variations";
const ROOT: u32 = 0;
const MAX_LINES: usize = 32;
const MAX_SAVE: usize = 3 * 1024 * 1024;

struct Workspace {
    session: Option<PlaySession>,
    study: Option<Study>,
    dark: DarkView,
    computer: Option<ComputerGame>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForkPoint {
    pub source_cursor: usize,
    pub return_cursor: usize,
    pub opening: bool,
}

struct Line {
    parent: Option<u32>,
    fork: Option<ForkPoint>,
    workspace: Option<Workspace>,
}

#[derive(Default)]
pub(crate) struct Variations {
    active: u32,
    next: u32,
    lines: BTreeMap<u32, Line>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    format: String,
    tree_version: u32,
    board_version: u32,
    active_id: u32,
    lines: Vec<StoredLine>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredLine {
    id: u32,
    parent_id: Option<u32>,
    fork: Option<ForkPoint>,
    source: StoredSource,
    perspective: Option<u8>,
    marks: Vec<StoredMark>,
    computer: Option<ComputerGame>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum StoredSource {
    Session {
        save: Value,
    },
    Jgs {
        name: String,
        bytes: Vec<u8>,
        cursor: usize,
    },
}

fn coordinates(session: Option<&PlaySession>, study: Option<&Study>) -> (usize, usize) {
    if let Some(study) = study {
        return study.coordinates();
    }
    session.map_or((0, 0), |session| {
        (session.cursor(), session.history().len())
    })
}

fn may_archive(session: Option<&PlaySession>, study: Option<&Study>, dark: &DarkView) -> bool {
    if let Some(study) = study {
        return study.archived_jgs().is_some();
    }
    session.is_some_and(|session| {
        dark.perspective.is_none()
            || session
                .practice_status()
                .is_some_and(|status| status.finished)
    })
}

impl App {
    fn take_workspace(&mut self) -> Workspace {
        Workspace {
            session: self.session.take(),
            study: self.study.take(),
            dark: std::mem::take(&mut self.dark),
            computer: self.computer.take(),
        }
    }

    fn use_workspace(&mut self, workspace: Workspace) {
        self.session = workspace.session;
        self.study = workspace.study;
        self.dark = workspace.dark;
        self.computer = workspace.computer;
    }

    pub(crate) fn record_fork(
        &mut self,
        source_cursor: usize,
        opening: bool,
    ) -> Result<(), RuleError> {
        if self.branches.lines.len() >= MAX_LINES || self.branches.next == u32::MAX {
            return Err(invalid("变例已达上限，请先删除不用的分支"));
        }
        let (return_cursor, _) = coordinates(self.session.as_ref(), self.study.as_ref());
        let parent = self.branches.active;
        let id = self.branches.next.max(1);
        let workspace = self.take_workspace();
        let source = self.branches.lines.entry(parent).or_insert(Line {
            parent: None,
            fork: None,
            workspace: None,
        });
        source.workspace = Some(workspace);
        self.branches.lines.insert(
            id,
            Line {
                parent: Some(parent),
                fork: Some(ForkPoint {
                    source_cursor,
                    return_cursor,
                    opening,
                }),
                workspace: None,
            },
        );
        self.branches.active = id;
        self.branches.next = id + 1;
        Ok(())
    }

    pub(crate) fn switch_branch(&mut self, id: u32) -> Result<(), RuleError> {
        if id == self.branches.active && self.branches.lines.contains_key(&id) {
            return Ok(());
        }
        let next = self
            .branches
            .lines
            .get_mut(&id)
            .and_then(|line| line.workspace.take())
            .ok_or_else(|| invalid("变例不存在"))?;
        let previous = self.take_workspace();
        self.branches
            .lines
            .get_mut(&self.branches.active)
            .expect("active variation")
            .workspace = Some(previous);
        self.branches.active = id;
        self.use_workspace(next);
        Ok(())
    }

    pub(crate) fn restore_replay(&mut self) -> Result<(), RuleError> {
        let (id, point) = self
            .branches
            .lines
            .get(&self.branches.active)
            .and_then(|line| line.parent.zip(line.fork))
            .ok_or_else(|| invalid("当前没有可返回的原棋谱"))?;
        self.switch_branch(id)?;
        let (_, length) = coordinates(self.session.as_ref(), self.study.as_ref());
        let cursor = point.return_cursor.min(length);
        if !self.seek_study(cursor)? {
            self.session
                .as_mut()
                .expect("variation has a session")
                .seek(cursor)?;
        }
        Ok(())
    }

    fn is_under(&self, mut node: u32, ancestor: u32) -> bool {
        while let Some(line) = self.branches.lines.get(&node) {
            if node == ancestor {
                return true;
            }
            let Some(parent) = line.parent else { break };
            node = parent;
        }
        false
    }

    pub(crate) fn delete_branch(&mut self, id: u32) -> Result<(), RuleError> {
        if !self.branches.lines.contains_key(&id) || self.is_under(self.branches.active, id) {
            return Err(invalid("请切换到变例之外，再删除该分支"));
        }
        let remove: Vec<_> = self
            .branches
            .lines
            .keys()
            .filter(|&&node| self.is_under(node, id))
            .copied()
            .collect();
        for node in remove {
            self.branches.lines.remove(&node);
        }
        if self.branches.lines.len() == 1 {
            self.branches.lines.clear();
        }
        Ok(())
    }

    pub(crate) fn branch_id(request: &Value) -> Result<u32, RuleError> {
        u32::try_from(number(request, "id")?).map_err(|_| invalid("变例编号无效"))
    }

    pub(crate) fn branch_state(&self) -> Value {
        if self.live.is_some() {
            return Value::Null;
        }
        self.branches.lines.get(&self.branches.active).and_then(|line| line.fork).map_or(Value::Null, |point| {
            json!({"source_cursor":point.source_cursor,"at":if point.opening {"opening"} else {"cursor"}})
        })
    }

    fn can_save_variations(&self) -> bool {
        self.board_v3.is_some()
            && self.branches.lines.values().all(|line| {
                if let Some(workspace) = &line.workspace {
                    may_archive(
                        workspace.session.as_ref(),
                        workspace.study.as_ref(),
                        &workspace.dark,
                    )
                } else {
                    may_archive(self.session.as_ref(), self.study.as_ref(), &self.dark)
                }
            })
    }

    pub(crate) fn variation_state(&self) -> Value {
        if self.live.is_some() || self.branches.lines.is_empty() {
            return Value::Null;
        }
        let nodes: Vec<_> = self
            .branches
            .lines
            .iter()
            .map(|(&id, line)| {
                let (cursor, length) = line.workspace.as_ref().map_or_else(
                    || coordinates(self.session.as_ref(), self.study.as_ref()),
                    |workspace| coordinates(workspace.session.as_ref(), workspace.study.as_ref()),
                );
                json!({"id":id,"parent_id":line.parent,
                "source_cursor":line.fork.map(|point| point.source_cursor),
                "at":line.fork.map(|point| if point.opening {"opening"} else {"cursor"}),
                "cursor":cursor,"length":length})
            })
            .collect();
        json!({"active_id":self.branches.active,"nodes":nodes,"can_save":self.can_save_variations()})
    }

    pub(crate) fn save_variations(&self) -> Result<Option<String>, RuleError> {
        if self.live.is_some() || self.branches.lines.is_empty() {
            return Ok(None);
        }
        if !self.can_save_variations() {
            return Err(invalid("变例含进行中的四暗练习，终局后可保存完整变例树"));
        }
        let board = self
            .board_v3
            .as_ref()
            .expect("archivable variations use board v3");
        let lines = self
            .branches
            .lines
            .iter()
            .map(|(&id, line)| {
                let (session, study, dark, computer) = line.workspace.as_ref().map_or(
                    (
                        self.session.as_ref(),
                        self.study.as_ref(),
                        &self.dark,
                        self.computer.as_ref(),
                    ),
                    |workspace| {
                        (
                            workspace.session.as_ref(),
                            workspace.study.as_ref(),
                            &workspace.dark,
                            workspace.computer.as_ref(),
                        )
                    },
                );
                let source = if let Some((name, bytes, cursor)) =
                    study.and_then(Study::archived_jgs)
                {
                    StoredSource::Jgs {
                        name: name.into(),
                        bytes: bytes.to_vec(),
                        cursor,
                    }
                } else {
                    let save = crate::save::save_v3(session.expect("archivable session"), board)?;
                    StoredSource::Session {
                        save: serde_json::from_str(&save)
                            .map_err(|error| invalid(error.to_string()))?,
                    }
                };
                Ok(StoredLine {
                    id,
                    parent_id: line.parent,
                    fork: line.fork,
                    source,
                    perspective: dark.perspective,
                    marks: dark.stored_marks(),
                    computer: computer.cloned(),
                })
            })
            .collect::<Result<_, RuleError>>()?;
        let archive = Archive {
            format: VARIATION_FORMAT.into(),
            tree_version: 1,
            board_version: board.board_version,
            active_id: self.branches.active,
            lines,
        };
        let result = serde_json::to_string(&archive).map_err(|error| invalid(error.to_string()))?;
        if result.len() > MAX_SAVE {
            return Err(invalid("变例档案超出 3 MiB，请删减分支后保存"));
        }
        Ok(Some(result))
    }

    pub(crate) fn load_variations(&mut self, value: Value) -> Result<(), RuleError> {
        let archive: Archive = serde_json::from_value(value)
            .map_err(|error| invalid(format!("变例存档无效：{error}")))?;
        let board = self
            .board_v3
            .as_ref()
            .ok_or_else(|| invalid("变例存档需要棋盘 v3"))?;
        if archive.tree_version != 1
            || archive.board_version != board.board_version
            || !(2..=MAX_LINES).contains(&archive.lines.len())
        {
            return Err(invalid("变例存档版本或分支数量不受支持"));
        }
        let mut entries = archive.lines;
        entries.sort_unstable_by_key(|line| line.id);
        let mut lines = BTreeMap::new();
        for entry in entries {
            match (entry.id, entry.parent_id, entry.fork) {
                (ROOT, None, None) => {}
                (id, Some(parent), Some(point))
                    if parent < id
                        && lines.contains_key(&parent)
                        && (!point.opening || point.source_cursor == 0) => {}
                _ => return Err(invalid("变例存档的分叉关系无效")),
            }
            if lines.contains_key(&entry.id) || entry.id == u32::MAX {
                return Err(invalid("变例编号重复或越界"));
            }
            let (session, study) = match entry.source {
                StoredSource::Session { save } => {
                    (Some(self.load_session_json(&save.to_string())?), None)
                }
                StoredSource::Jgs {
                    name,
                    bytes,
                    cursor,
                } => (None, Some(self.restore_archived_jgs(bytes, &name, cursor)?)),
            };
            if let Some(computer) = &entry.computer {
                if !session
                    .as_ref()
                    .is_some_and(|session| computer.valid_for(session))
                {
                    return Err(invalid("变例的电脑设置与对局记录不一致"));
                }
            }
            let (_, length) = coordinates(session.as_ref(), study.as_ref());
            let dark = DarkView::from_stored(entry.perspective, entry.marks, length)?;
            if !may_archive(session.as_ref(), study.as_ref(), &dark) {
                return Err(invalid("变例存档含未经公开的四暗局面"));
            }
            lines.insert(
                entry.id,
                Line {
                    parent: entry.parent_id,
                    fork: entry.fork,
                    workspace: Some(Workspace {
                        session,
                        study,
                        dark,
                        computer: entry.computer,
                    }),
                },
            );
        }
        let workspace = lines
            .get_mut(&archive.active_id)
            .and_then(|line| line.workspace.take())
            .ok_or_else(|| invalid("存档中的当前变例不存在"))?;
        let next = lines.last_key_value().expect("nonempty tree").0 + 1;
        self.branches = Variations {
            active: archive.active_id,
            next,
            lines,
        };
        self.use_workspace(workspace);
        Ok(())
    }
}
