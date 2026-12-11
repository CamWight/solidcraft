//! What drawings read of their design, kept while only drawings change (#30731): what a component
//! weighs and is made of (a title block's or a note's mass and material fields), and each parts
//! list's rows. A sheet's text is read again after every drawing edit, and a drag on the sheet is an
//! edit a frame: reading a large assembly again for each one cost every frame 30-100 ms.
//!
//! Kept for one design and model state, each held as it is, so any change to the design is another
//! one and is read afresh. [`Session::edit_drawing`] changes only a drawing, so it carries what was
//! read to the design it leaves ([`Session::carry_design_reads`]).

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use solidcraft_doc::bom::{Mass, Tree};
use solidcraft_doc::drawing::table::PartsList;
use solidcraft_doc::{Document, ModelState};
use solidcraft_geom::table::Row;

use crate::Session;

/// What drawings read of one state of the design.
#[derive(Default)]
pub(crate) struct DesignReads {
    /// The design and model state they were read from.
    from: Option<(Arc<Document>, Weak<ModelState>)>,
    /// What each component weighs and is made of, by id: none when it can't be weighed.
    weighed: HashMap<u64, Option<(Mass, Vec<String>)>>,
    /// Each parts list's rows, by its table's id, with what in the drawing they were read for.
    lists: HashMap<u64, (ListKey, Result<Vec<Row>, String>)>,
    /// How many times the design was read (a tree of it made), which tests count.
    pub(crate) reads: usize,
}

/// What in the drawing a parts list's rows are read for: the list, whether a column shows a mass,
/// the occurrences its balloons point at, and the drawing's units.
#[derive(Clone, PartialEq)]
pub(crate) struct ListKey {
    pub list: PartsList,
    pub mass: bool,
    pub balloons: Vec<Vec<u64>>,
    pub units: String,
}

impl DesignReads {
    /// How many reads it holds: they are all of one state of the design, so a long session of edits never
    /// grows it.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.weighed.len() + self.lists.len()
    }

    /// Ready to answer for `doc` and `state`: what was read of another design is forgotten.
    fn of(&mut self, doc: &Arc<Document>, state: &Arc<ModelState>) {
        let same = self.from.as_ref().is_some_and(|(was, read)| Arc::ptr_eq(was, doc) && std::ptr::eq(read.as_ptr(), Arc::as_ptr(state)));
        if !same {
            self.weighed.clear();
            self.lists.clear();
            self.from = Some((doc.clone(), Arc::downgrade(state)));
        }
    }
}

impl Session {
    /// What component `id` weighs and is made of ([`Tree::component`]), as the design is now: none
    /// when it can't be weighed. Weighed once for each state of the design.
    pub(crate) fn weighed_component(&self, id: u64) -> Option<(Mass, Vec<String>)> {
        self.design_read(
            |reads| reads.weighed.get(&id).cloned(),
            |tree| tree.component(id).ok(),
            |reads, weighed| {
                reads.weighed.insert(id, weighed.clone());
            },
        )
    }

    /// The rows of parts list `table`, read for `key`: made by `make` from a tree of the design the
    /// first time they are asked for, then kept until the design or `key` changes.
    pub(crate) fn listed_rows(
        &self,
        table: u64,
        key: ListKey,
        make: impl FnOnce(&mut Tree<'_>) -> Result<Vec<Row>, String>,
    ) -> Result<Vec<Row>, String> {
        self.design_read(
            |reads| reads.lists.get(&table).filter(|(was, _)| *was == key).map(|(_, rows)| rows.clone()),
            make,
            |reads, rows| {
                reads.lists.insert(table, (key.clone(), rows.clone()));
            },
        )
    }

    /// Carry what was read of design `from` to `to`, which a change to its drawings alone made of it.
    pub(crate) fn carry_design_reads(&self, from: &Arc<Document>, to: &Arc<Document>) {
        if let Ok(mut reads) = self.design_reads.lock()
            && let Some((was, _)) = reads.from.as_mut()
            && Arc::ptr_eq(was, from)
        {
            *was = to.clone();
        }
    }

    /// A read of the design: `known`'s answer when it was read before, else `read` of a tree of it,
    /// kept by `keep`. The tree is made outside the lock; a poisoned lock reads it each time.
    fn design_read<T>(
        &self,
        known: impl FnOnce(&DesignReads) -> Option<T>,
        read: impl FnOnce(&mut Tree<'_>) -> T,
        keep: impl FnOnce(&mut DesignReads, &T),
    ) -> T {
        let state = self.model.state();
        if let Ok(mut reads) = self.design_reads.lock() {
            reads.of(&self.doc, &state);
            if let Some(answer) = known(&reads) {
                return answer;
            }
            reads.reads += 1;
        }
        let answer = read(&mut Tree::new(&self.doc, &state));
        if let Ok(mut reads) = self.design_reads.lock() {
            reads.of(&self.doc, &state);
            keep(&mut reads, &answer);
        }
        answer
    }
}
