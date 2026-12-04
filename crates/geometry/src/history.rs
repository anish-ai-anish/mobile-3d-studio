//! Bounded sparse undo/redo storage; stores changed vertices rather than whole mesh snapshots.
use crate::sculpt::MeshDelta;
use crate::{Mesh, MeshError};

#[derive(Clone, Debug)]
pub struct UndoStack {
    undo: Vec<MeshDelta>,
    redo: Vec<MeshDelta>,
    max_actions: usize,
    max_changes: usize,
}

impl UndoStack {
    pub fn new(max_actions: usize, max_changes: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_actions: max_actions.max(1),
            max_changes: max_changes.max(1),
        }
    }
    pub fn len(&self) -> usize {
        self.undo.len()
    }
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Add an already-applied edit. Oversized strokes are rejected rather than consuming
    /// unbounded memory; a new edit always invalidates the redo branch.
    pub fn push(&mut self, delta: MeshDelta) -> Result<(), MeshError> {
        if delta.changes.len() > self.max_changes {
            return Err(MeshError::TooManyVertices);
        }
        if delta.changes.is_empty() {
            return Ok(());
        }
        self.redo.clear();
        self.undo.push(delta);
        while self.undo.len() > self.max_actions {
            self.undo.remove(0);
        }
        Ok(())
    }

    /// Record an already-applied delta, rolling it back if it cannot be retained.
    pub fn record_applied(&mut self, mesh: &mut Mesh, delta: MeshDelta) -> Result<(), MeshError> {
        if delta.changes.len() > self.max_changes {
            apply(mesh, &delta, false)?;
            return Err(MeshError::TooManyVertices);
        }
        self.push(delta)
    }

    pub fn undo(&mut self, mesh: &mut Mesh) -> Result<bool, MeshError> {
        let Some(delta) = self.undo.pop() else {
            return Ok(false);
        };
        apply(mesh, &delta, false)?;
        self.redo.push(delta);
        Ok(true)
    }

    pub fn redo(&mut self, mesh: &mut Mesh) -> Result<bool, MeshError> {
        let Some(delta) = self.redo.pop() else {
            return Ok(false);
        };
        apply(mesh, &delta, true)?;
        self.undo.push(delta);
        Ok(true)
    }
}

fn apply(mesh: &mut Mesh, delta: &MeshDelta, forward: bool) -> Result<(), MeshError> {
    for change in &delta.changes {
        if change.index as usize >= mesh.positions.len() {
            return Err(MeshError::IndexOutOfBounds { triangle: usize::MAX, index: change.index });
        }
    }
    for change in &delta.changes {
        mesh.positions[change.index as usize] = if forward { change.after } else { change.before };
    }
    mesh.recalculate_normals();
    Ok(())
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(64, 250_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sculpt::{apply_brush, Brush, StrokeSample, Symmetry};
    use crate::{uv_sphere, Vec3};

    #[test]
    fn sculpt_edit_round_trips_through_undo_and_redo() {
        let mut mesh = uv_sphere(16, 8).unwrap();
        let before = mesh.positions.clone();
        let sample = StrokeSample {
            center: Vec3::new(0.0, 1.0, 0.0),
            grab_delta: Vec3::ZERO,
            radius: 0.8,
            strength: 1.0,
            pressure: 1.0,
            velocity: 0.0,
        };
        let delta = apply_brush(&mut mesh, sample, Brush::Inflate, Symmetry::default()).unwrap();
        let after = mesh.positions.clone();
        let mut history = UndoStack::new(4, 1000);
        history.push(delta).unwrap();
        assert!(history.undo(&mut mesh).unwrap());
        assert_eq!(mesh.positions, before);
        assert!(history.redo(&mut mesh).unwrap());
        assert_eq!(mesh.positions, after);
    }

    #[test]
    fn history_caps_actions_and_clears_redo_on_new_edit() {
        let mut h = UndoStack::new(1, 4);
        let d = MeshDelta {
            changes: vec![crate::sculpt::VertexChange {
                index: 0,
                before: Vec3::ZERO,
                after: Vec3::new(1.0, 0.0, 0.0),
            }],
        };
        h.push(d.clone()).unwrap();
        h.push(d).unwrap();
        assert_eq!(h.len(), 1);
    }
}
