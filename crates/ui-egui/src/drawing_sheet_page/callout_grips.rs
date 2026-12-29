//! A selected callout's arrow tips, as grips on the sheet (#36468): a tip drags onto a hole's edge, its own to
//! end where it is let go of, or another hole's to point at that one. The grip path is the sheet's shared one
//! ([`super::grips`]): nothing is sent while a tip drags, the edge it would land on is shaded, and letting go
//! runs one `drawing.note.edit`, so a drag is one undo step. Its text drags as any note's does. Where the tips
//! are drawn is the engine's ([`NoteState::leaders_mm`]); which edges are a callout's is its tool's ([`callout`]).
//!
//! [`NoteState::leaders_mm`]: solidcraft_engine::drawing_scene::NoteState::leaders_mm
use cad_values::Vec2;
use egui::{Color32, CursorIcon, Modifiers, Pos2, Stroke};
use serde_json::{Value, json};
use solidcraft_engine::doc::drawing::callout::CalloutKind;

use super::OnScreen;
use super::grips::{GripSet, Handle, Look, Sheet};
use crate::{
    SolveApp,
    drawing_workspace::callout::{self, Target},
};

/// A callout's leaders as its grips have them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Leaders {
    note: u64,
    kind: CalloutKind,
    sheet: u64,
    /// Each leader's tip on paper and the point its line runs to, the one of the hole it reads first.
    ends: Vec<[Vec2; 2]>,
    landing: Landing,
}

/// Where the tip dragged would land.
#[derive(Clone, Debug, PartialEq)]
enum Landing {
    /// It is where it was.
    Still,
    /// Over no edge a callout of this kind can point at, or where the view draws none to end on.
    Nowhere,
    Over(Target),
    /// Let go of: what the command takes.
    On(Value),
}

impl Leaders {
    /// Callout `object`'s leaders as `sheet` draws them. None while its view is drawn out of date, whose edges
    /// under the pointer are its last drawing, and unless each of its leaders is drawn, so that each tip is one
    /// of them by its place in the record.
    pub(super) fn of(sheet: Sheet, object: u64) -> Option<Leaders> {
        let note = sheet.drawing.notes.by_id(object)?;
        let kind = note.callout.as_ref()?.of.kind();
        let view = note.anchor.view()?;
        let state = sheet.notes.iter().find(|state| state.note == object)?;
        let whole = state.leaders_mm.len() == 1 + note.branches.len();
        (whole && !sheet.stale.contains(&view)).then(|| Leaders {
            note: object,
            kind,
            sheet: sheet.drawing.view(view).map_or(0, |view| view.sheet),
            ends: state.leaders_mm.clone(),
            landing: Landing::Still,
        })
    }
}

impl GripSet for Leaders {
    /// A leader, by its place in the record.
    type Grip = usize;

    fn command(&self) -> &'static str {
        "drawing.note.edit"
    }

    fn object(&self) -> u64 {
        self.note
    }

    fn handles(&self, _: OnScreen) -> Vec<Handle<usize>> {
        let handle = |(i, [tip, _]): (usize, &[Vec2; 2])| Handle { grip: i, at: *tip, look: Look::Round, name: format!("callout_tip_{i}") };
        self.ends.iter().enumerate().map(handle).collect()
    }

    /// A press on the callout's text or line drags the callout, as any note's.
    fn off_handle(&self, _: OnScreen, _: Pos2) -> Option<usize> {
        None
    }

    fn reshape(&self, grip: usize, _: Vec2, by: Vec2, _: Modifiers) -> Leaders {
        let mut moved = self.clone();
        if let Some([tip, _]) = moved.ends.get_mut(grip) {
            *tip += by;
        }
        moved
    }

    /// What is under the pointer: the edge the tip lands on, and once it is let go of, the change that keeps it
    /// there.
    fn land(&mut self, app: &mut SolveApp, at: OnScreen, grip: usize, to: Vec2, _held: Modifiers, dropped: bool) {
        self.landing = match callout::under(app, self.kind, at, self.sheet, to, super::HOVER_BAND / at.scale) {
            Some(target) if dropped => callout::moved_leader(app, self.note, grip, &target, to).map_or(Landing::Nowhere, Landing::On),
            Some(target) => Landing::Over(target),
            None => Landing::Nowhere,
        };
    }

    fn release(&self) -> Result<Value, String> {
        match &self.landing {
            Landing::On(params) => Ok(params.clone()),
            // Not let go of: the drag asks only whether it could be.
            Landing::Still | Landing::Over(_) => Ok(json!({})),
            Landing::Nowhere => Err(match self.kind {
                CalloutKind::Hole => tr!("ui.drawing_callout.drop_on_hole").to_owned(),
                CalloutKind::Chamfer => tr!("ui.drawing_callout.drop_on_chamfer").to_owned(),
            }),
        }
    }

    /// Each leader to its tip, the one dragged at the pointer, and the edge it would land on.
    fn paint_live(&self, painter: &egui::Painter, at: OnScreen, colour: Color32) {
        if let Landing::Over(target) = &self.landing {
            target.paint(painter, at);
        }
        for [tip, from] in &self.ends {
            painter.line_segment([at.screen(*from), at.screen(*tip)], Stroke::new(1.5, colour));
        }
    }

    fn cursor(_: usize) -> CursorIcon {
        CursorIcon::Grab
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drag moves only the tip it took, and one let go of over no hole sends nothing and says why.
    #[test]
    fn a_dragged_tip_moves_alone_and_needs_an_edge_to_land_on() {
        let ends = vec![[Vec2::new(10.0, 10.0), Vec2::new(30.0, 40.0)], [Vec2::new(50.0, 10.0), Vec2::new(30.0, 40.0)]];
        let leaders = Leaders { note: 7, kind: CalloutKind::Hole, sheet: 1, ends, landing: Landing::Still };
        let moved = leaders.reshape(1, Vec2::ZERO, Vec2::new(5.0, -3.0), Modifiers::NONE);
        assert_eq!(moved.ends, [[Vec2::new(10.0, 10.0), Vec2::new(30.0, 40.0)], [Vec2::new(55.0, 7.0), Vec2::new(30.0, 40.0)]]);
        assert!(Leaders { landing: Landing::Nowhere, ..moved.clone() }.release().is_err());
        let params = json!({"note": "n", "set": {}});
        assert_eq!(Leaders { landing: Landing::On(params.clone()), ..moved }.release(), Ok(params));
    }
}
