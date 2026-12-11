use std::collections::VecDeque;

use seepui_core::Rect;

use crate::annotation::{Annotation, AnnotationId};

/// Maximum number of undo commands retained in memory per editing session.
const MAX_HISTORY_DEPTH: usize = 100;

/// Reversible editor command for undo/redo support.
#[derive(Debug, Clone)]
pub enum EditCommand {
    Add(Annotation),
    Remove {
        index: usize,
        annotation: Annotation,
    },
    Update {
        before: Annotation,
        after: Annotation,
    },
    /// The capture selection was moved or resized. It shares the stack with annotation edits so
    /// undo walks back through both in the order they happened.
    Selection {
        before: Rect,
        after: Rect,
    },
}

/// Bounded undo/redo command stack.
#[derive(Debug, Default, Clone)]
pub struct EditHistory {
    undo_stack: VecDeque<EditCommand>,
    redo_stack: Vec<EditCommand>,
}

impl EditHistory {
    pub fn push(&mut self, cmd: EditCommand) {
        if self.undo_stack.len() >= MAX_HISTORY_DEPTH {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(cmd);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Reverts the latest command. A selection command writes its old rect into `selection`.
    pub fn undo(&mut self, annotations: &mut Vec<Annotation>, selection: &mut Option<Rect>) -> bool {
        let Some(cmd) = self.undo_stack.pop_back() else {
            return false;
        };
        match &cmd {
            EditCommand::Add(item) => {
                if let Some(pos) = annotations.iter().rposition(|a| a.id == item.id) {
                    annotations.remove(pos);
                }
            }
            EditCommand::Remove { index, annotation } => {
                let idx = (*index).min(annotations.len());
                annotations.insert(idx, annotation.clone());
            }
            EditCommand::Update { before, .. } => {
                if let Some(slot) = annotations.iter_mut().find(|a| a.id == before.id) {
                    *slot = before.clone();
                }
            }
            EditCommand::Selection { before, .. } => {
                *selection = Some(*before);
            }
        }
        self.redo_stack.push(cmd);
        true
    }

    /// Re-applies the latest undone command. A selection command writes its new rect into
    /// `selection`.
    pub fn redo(&mut self, annotations: &mut Vec<Annotation>, selection: &mut Option<Rect>) -> bool {
        let Some(cmd) = self.redo_stack.pop() else {
            return false;
        };
        match &cmd {
            EditCommand::Add(item) => {
                annotations.push(item.clone());
            }
            EditCommand::Remove { annotation, .. } => {
                if let Some(pos) = annotations.iter().rposition(|a| a.id == annotation.id) {
                    annotations.remove(pos);
                }
            }
            EditCommand::Update { after, .. } => {
                if let Some(slot) = annotations.iter_mut().find(|a| a.id == after.id) {
                    *slot = after.clone();
                }
            }
            EditCommand::Selection { after, .. } => {
                *selection = Some(*after);
            }
        }
        if self.undo_stack.len() >= MAX_HISTORY_DEPTH {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(cmd);
        true
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn remove_by_id(
        &mut self,
        annotations: &mut Vec<Annotation>,
        id: AnnotationId,
    ) -> Option<Annotation> {
        let index = annotations.iter().position(|a| a.id == id)?;
        let annotation = annotations.remove(index);
        self.push(EditCommand::Remove {
            index,
            annotation: annotation.clone(),
        });
        Some(annotation)
    }
}
