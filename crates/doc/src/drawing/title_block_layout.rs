//! Rearranging a title block (#19012): its cells moved, resized, taken out and put in, as the Title
//! Block window's Layout tab does. Each step is a function from one [`TitleBlock`] to another; nothing
//! here changes a sheet or draws.
//!
//! - **What a block takes is the block's own rule.** Every answer passes [`TitleBlock::validate`], and
//!   [`least`] asks it for the smallest cell, so no limit is written a second time.
//! - **No empty place.** A line moves with the cells on both its sides, a cell taken out leaves its room
//!   to a neighbour, and one put in takes its room from the cells beside it or makes the block higher. A
//!   place stays empty only when no neighbour could take it and stay a rectangle: each of its sides is on a
//!   longer one, which blocks made of rows and columns seldom come to.
//! - **A locked cell keeps its size.** Every step takes the [`Locks`]: a locked cell may slide, and the
//!   cells beside it give or take the room; a step that could only be done by its size is refused in its
//!   name. A step on any other cell never asks for its lock.
//! - **The ready-made cells are the built-in blocks'** ([`ready_made`]): their names, labels and fields
//!   are written there alone.
//!
//! Lengths are sheet millimetres from the block's lower-right corner, as a cell's rectangle is. What the
//! pointer takes ([`grab`], [`target`]) also has the size of a screen point on paper, so a line and a
//! cell are as easy to take at every size of the picture.
//!
//! **Cost:** at most 64 cells, each looked at a few times; a check is every pair of them.

use std::collections::{BTreeMap, BTreeSet};

use cad_values::Vec2;
use solidcraft_geom::cell::{CellAlign, Content, Fit, PaperText};
use solidcraft_geom::title_block::{self, Cell, CellKind, Invalid, Label, TextCell, TitleBlock};

/// What a dragged line or a typed side steps by.
pub const STEP_MM: f64 = 0.5;
/// How far from a line the pointer takes it, in screen points: never more than a quarter of the shorter
/// side of the cell it is in, so the middle of every cell takes the cell.
pub const GRAB_POINTS: f64 = 4.0;
/// How near another line of the block a dragged one catches on it, in screen points.
pub const CATCH_POINTS: f64 = 2.5;
/// The narrowest a cell gets by a drag or by making room: the block's own rule would take 3 mm, which
/// hardly a word fits.
const LEAST_WIDTH_MM: f64 = 5.0;
/// How far in from a cell's left and right side a drop goes beside it: this share of its width, and at
/// most [`BESIDE_POINTS`].
const BESIDE: f64 = 0.30;
const BESIDE_POINTS: f64 = 12.0;
/// The share of a cell's height, from its top and its bottom, where a drop goes above and below it.
const STACKED: f64 = 0.32;
/// Two places closer than this are one.
const SAME_MM: f64 = 1e-6;

/// Across the paper and up it, as they index a cell's `[x0, y0, x1, y1]`.
const X: usize = 0;
const Y: usize = 1;

type Rect = [f64; 4];

/// The cells whose size nothing changes, by name.
pub type Locks = BTreeSet<String>;

/// Why a step can't be taken.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The cells it would take room from have none to give, or the border has none for a higher block.
    NoRoom,
    /// The block's own rule says no.
    Check(Invalid),
    /// The block has no such cell, or none the step is for.
    NoCell,
    /// It would change the size of this cell, which is locked.
    Locked(String),
}

/// `to` when each of `locked` it still has is as wide and as high as in `was`.
fn kept(to: TitleBlock, was: &TitleBlock, locked: &Locks) -> Result<TitleBlock, Refused> {
    let size = |rect: Rect| [side(rect, X), side(rect, Y)];
    let changed = locked.iter().find(|name| match (named(was, name), named(&to, name)) {
        (Some(was), Some(is)) => size(was.rect_mm).into_iter().zip(size(is.rect_mm)).any(|(was, is)| !same(was, is)),
        _ => false,
    });
    match changed {
        Some(name) => Err(Refused::Locked(name.clone())),
        None => Ok(to),
    }
}

/// The cells a title block can be given, each as a built-in block has it: the default block's, then those only the
/// ISO 7200 one has (the compact one's are among these).
pub fn ready_made() -> Vec<Cell> {
    let mut cells = title_block::default_block().cells;
    for cell in title_block::iso_7200_block().cells {
        if !cells.iter().any(|known| known.name == cell.name) {
            cells.push(cell);
        }
    }
    cells
}

/// The ready-made cells `block` doesn't have, in the letter heights most of its own cells have.
pub fn to_add(block: &TitleBlock) -> Vec<Cell> {
    let missing = ready_made().into_iter().filter(|cell| named(block, &cell.name).is_none());
    missing.map(|cell| dressed(block, cell)).collect()
}

/// `cell` with the label height most of `block`'s cells have, and their value height when it is lower
/// than its own.
fn dressed(block: &TitleBlock, mut cell: Cell) -> Cell {
    let labels = block.cells.iter().filter_map(|cell| cell.label.as_ref().map(|label| label.cap_mm));
    if let (Some(label), Some(cap_mm)) = (&mut cell.label, most_common(labels)) {
        label.cap_mm = cap_mm;
    }
    let values = block.cells.iter().filter_map(|cell| match &cell.kind {
        CellKind::Text(text) => Some(text.cap_mm),
        CellKind::ProjectionSymbol => None,
    });
    if let (CellKind::Text(text), Some(cap_mm)) = (&mut cell.kind, most_common(values)) {
        text.cap_mm = text.cap_mm.min(cap_mm);
    }
    cell
}

/// The value most of `values` are, the lowest of those as common.
fn most_common(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut sorted: Vec<f64> = values.collect();
    sorted.sort_by(f64::total_cmp);
    let mut best: Option<(usize, f64)> = None;
    for alike in sorted.chunk_by(|a, b| a == b) {
        if best.is_none_or(|(count, _)| alike.len() > count) {
            best = alike.first().map(|value| (alike.len(), *value));
        }
    }
    best.map(|(_, value)| value)
}

fn index(block: &TitleBlock, name: &str) -> Result<usize, Refused> {
    block.cells.iter().position(|cell| cell.name == name).ok_or(Refused::NoCell)
}

fn named<'a>(block: &'a TitleBlock, name: &str) -> Option<&'a Cell> {
    block.cells.iter().find(|cell| cell.name == name)
}

/// `cell_1`, or the first after it that isn't `taken`: a cell of one's own. Typed text and logos are kept by their
/// cells' names, so a name another sheet's block has, or one that has text, is taken too.
pub fn free_name(taken: impl Fn(&str) -> bool) -> String {
    (1u64..).map(|n| format!("cell_{n}")).find(|name| !taken(name)).unwrap_or_default()
}

/// How wide and high a cell of one's own is before its place says otherwise, in millimetres.
const OWN_MM: [f64; 2] = [40.0, 10.0];

/// An empty cell of one's own labelled `label`, in the letters most of `block`'s cells have, named as none of its
/// cells is and none of `used`.
pub fn own_cell(block: &TitleBlock, used: &BTreeSet<String>, label: &str) -> Cell {
    let label = Label { text: PaperText::typed(label), cap_mm: 1.8, align: CellAlign::Start };
    let text = TextCell {
        content: Content(Vec::new()),
        cap_mm: 2.5,
        align: CellAlign::Start,
        fit: Fit::default(),
        image: None,
        mass_unit: None,
        date_format: false,
    };
    let rect_mm = [-OWN_MM[X], 0.0, 0.0, OWN_MM[Y]];
    dressed(
        block,
        Cell { name: free_name(|name| used.contains(name) || named(block, name).is_some()), rect_mm, label: Some(label), kind: CellKind::Text(text) },
    )
}

fn side(rect: Rect, axis: usize) -> f64 {
    rect[axis + 2] - rect[axis]
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < SAME_MM
}

/// Whether `a` and `b` lie across from each other along `axis`: they share some of the other one.
fn facing(a: Rect, b: Rect, axis: usize) -> bool {
    let other = 1 - axis;
    a[other] < b[other + 2] - SAME_MM && b[other] < a[other + 2] - SAME_MM
}

/// The most whole steps in `mm`.
fn steps(mm: f64) -> f64 {
    ((mm + SAME_MM) / STEP_MM).floor() * STEP_MM
}

fn checked(block: TitleBlock) -> Result<TitleBlock, Refused> {
    match block.validate() {
        Ok(()) => Ok(block),
        Err(why) => Err(Refused::Check(why)),
    }
}

/// The least `cell` may be along `axis`, in whole steps: what [`TitleBlock::validate`] takes with the
/// block's outline on all its sides, and never more than it already is. Its width is also at least
/// [`LEAST_WIDTH_MM`].
fn least(block: &TitleBlock, cell: &Cell, axis: usize) -> f64 {
    /// The longest side a block has.
    const MOST_MM: f64 = 1000.0;
    let takes = |count: u32| {
        let mut size = [MOST_MM; 2];
        size[axis] = f64::from(count) * STEP_MM;
        let alone = Cell { rect_mm: [-size[X], 0.0, 0.0, size[Y]], ..cell.clone() };
        TitleBlock { size_mm: Vec2::new(size[X], size[Y]), cells: vec![alone], ..*block }.validate().is_ok()
    };
    let (mut no, mut yes) = (0_u32, (MOST_MM / STEP_MM) as u32);
    while yes - no > 1 {
        let middle = no + (yes - no) / 2;
        if takes(middle) {
            yes = middle;
        } else {
            no = middle;
        }
    }
    let rule = f64::from(yes) * STEP_MM;
    let least = if axis == X { rule.max(LEAST_WIDTH_MM) } else { rule };
    least.min(side(cell.rect_mm, axis))
}

/// A line of the block that a drag moves, with the cells on both its sides: a line up the paper only as
/// far as the cells beside it go (the rows above and below keep theirs), one across it as far as it runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Whether it runs up the paper, and so moves across it.
    pub upright: bool,
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

impl Line {
    fn axis(&self) -> usize {
        if self.upright { X } else { Y }
    }

    /// Whether `rect` ends on it (`end` true), or starts on it.
    fn bounds(&self, rect: Rect, end: bool) -> bool {
        let (axis, other) = (self.axis(), 1 - self.axis());
        let edge = if end { rect[axis + 2] } else { rect[axis] };
        same(edge, self.at) && rect[other] < self.to - SAME_MM && self.from < rect[other + 2] - SAME_MM
    }

    fn touches(&self, rect: Rect) -> bool {
        self.bounds(rect, true) || self.bounds(rect, false)
    }

    /// Whether it is the block's own left or top edge.
    fn is_edge(&self, block: &TitleBlock) -> bool {
        if self.upright { same(self.at, -block.size_mm.x) } else { same(self.at, block.size_mm.y) }
    }
}

/// The line of `block` along `axis` at `at` that holds the piece `from..to`: none on the block's right
/// and bottom edges, which stay in the sheet's corner.
fn line(block: &TitleBlock, axis: usize, at: f64, [from, to]: [f64; 2]) -> Option<Line> {
    if same(at, 0.0) {
        return None;
    }
    let other = 1 - axis;
    let mut line = Line { upright: axis == X, at, from, to };
    // The block's edge moves whole; a line across the paper goes on where the next piece starts; one up
    // it only where a cell is on both.
    let joins = match axis {
        _ if line.is_edge(block) => f64::INFINITY,
        Y => SAME_MM,
        _ => -SAME_MM,
    };
    loop {
        let was = line;
        for cell in &block.cells {
            let rect = cell.rect_mm;
            let on_it = same(rect[axis], at) || same(rect[axis + 2], at);
            if on_it && rect[other] < line.to + joins && line.from < rect[other + 2] + joins {
                (line.from, line.to) = (line.from.min(rect[other]), line.to.max(rect[other + 2]));
            }
        }
        if line == was {
            return Some(line);
        }
    }
}

/// What the pointer takes on the block's picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Grab {
    Cell(String),
    Line(Line),
}

/// The cell of `block` at `at`.
fn cell_at(block: &TitleBlock, at: Vec2) -> Option<&Cell> {
    block.cells.iter().find(|cell| {
        let [x0, y0, x1, y1] = cell.rect_mm;
        x0 <= at.x && at.x <= x1 && y0 <= at.y && at.y <= y1
    })
}

/// What a press at `at` takes, a screen point being `point_mm` on paper: a line within
/// [`GRAB_POINTS`] of it and a quarter of its cell's shorter side, else the cell. Just outside the
/// cells (off the block, or in an empty place) only their lines.
pub fn grab(block: &TitleBlock, at: Vec2, point_mm: f64) -> Option<Grab> {
    let within = cell_at(block, at);
    let at = [at.x, at.y];
    let mut nearest: Option<(f64, Line)> = None;
    for cell in block.cells.iter().filter(|cell| within.is_none_or(|within| within.name == cell.name)) {
        let rect = cell.rect_mm;
        let reach = (GRAB_POINTS * point_mm).min(side(rect, X).min(side(rect, Y)) / 4.0);
        for (axis, edge) in [(X, rect[0]), (X, rect[2]), (Y, rect[1]), (Y, rect[3])] {
            let (other, away) = (1 - axis, (at[axis] - edge).abs());
            let beside = rect[other] <= at[other] && at[other] <= rect[other + 2];
            if beside && away <= reach && nearest.is_none_or(|(near, _)| away < near) {
                nearest = line(block, axis, edge, [rect[other], rect[other + 2]]).map(|line| (away, line)).or(nearest);
            }
        }
    }
    let cell = || within.map(|cell| Grab::Cell(cell.name.clone()));
    nearest.map(|(_, line)| Grab::Line(line)).or_else(cell)
}

/// The locked cell that keeps `line` of `block` where it is, if one does.
pub fn holds<'a>(block: &'a TitleBlock, locked: &Locks, line: &Line) -> Option<&'a Cell> {
    block.cells.iter().find(|cell| line.touches(cell.rect_mm) && locked.contains(&cell.name))
}

/// The cell next to `name` across the paper (`across`) or up and down it, on the right or above when `forward`
/// says so: the one nearest it, and of those the one that shares the most of its side.
pub fn neighbour<'a>(block: &'a TitleBlock, name: &str, across: bool, forward: bool) -> Option<&'a Cell> {
    let own = named(block, name)?.rect_mm;
    let (axis, other) = if across { (X, Y) } else { (Y, X) };
    let away = |rect: Rect| if forward { rect[axis] - own[axis + 2] } else { own[axis] - rect[axis + 2] };
    let shared = |rect: Rect| rect[other + 2].min(own[other + 2]) - rect[other].max(own[other]);
    let beside = block.cells.iter().filter(|cell| cell.name != name && facing(cell.rect_mm, own, axis) && away(cell.rect_mm) > -SAME_MM);
    beside.min_by(|a, b| {
        let (near, far) = (away(a.rect_mm), away(b.rect_mm));
        if same(near, far) { shared(b.rect_mm).total_cmp(&shared(a.rect_mm)) } else { near.total_cmp(&far) }
    })
}

/// The block with a line moved.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub block: TitleBlock,
    /// Where the line is now.
    pub at: f64,
    /// It is where another line of the block is, having caught on it.
    pub in_line: bool,
    /// The cell that let it go no farther: as small as it gets, or in its way.
    pub stopped_by: Option<String>,
}

/// `line` of `block` moved to `to`: to another line of the block within `catch_mm`, else to the nearest
/// step, and no farther than its cells take: not at all when one of them is locked, which `stopped_by` then
/// names. The block's own edge goes no farther than `room`, what its sheet's border has for the block.
pub fn move_line(block: &TitleBlock, locked: &Locks, line: &Line, to: f64, catch_mm: f64, room: Vec2) -> Moved {
    if let Some(cell) = holds(block, locked, line) {
        return Moved { block: block.clone(), at: line.at, in_line: false, stopped_by: Some(cell.name.clone()) };
    }
    let axis = line.axis();
    let edge = line.is_edge(block);
    let others: Vec<&Cell> = block.cells.iter().filter(|cell| !line.touches(cell.rect_mm)).collect();
    // How far it goes each way, with the cell that says so.
    let mut low: Vec<(f64, Option<&str>)> = Vec::new();
    let mut high: Vec<(f64, Option<&str>)> = Vec::new();
    if edge {
        if line.upright { low.push((-room.x, None)) } else { high.push((room.y, None)) }
    }
    for cell in &block.cells {
        let rect = cell.rect_mm;
        // What is in the way of a cell that ends or starts on it, across an empty place.
        let ahead = || others.iter().filter(|other| facing(other.rect_mm, rect, axis));
        if line.bounds(rect, true) {
            low.push((rect[axis] + least(block, cell, axis), Some(&cell.name)));
            high.extend(ahead().map(|other| (other.rect_mm[axis], Some(other.name.as_str()))).filter(|(at, _)| *at > line.at - SAME_MM));
        } else if line.bounds(rect, false) {
            high.push((rect[axis + 2] - least(block, cell, axis), Some(&cell.name)));
            low.extend(ahead().map(|other| (other.rect_mm[axis + 2], Some(other.name.as_str()))).filter(|(at, _)| *at < line.at + SAME_MM));
        }
    }
    let low = low.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
    let high = high.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    let lines = others.iter().flat_map(|cell| [cell.rect_mm[axis], cell.rect_mm[axis + 2]]);
    let caught = lines.filter(|at| (at - to).abs() <= catch_mm).min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs()));
    let wanted = caught.unwrap_or_else(|| (to / STEP_MM).round() * STEP_MM);
    let (at, stopped_by) = match (low, high) {
        (Some((low, by)), _) if wanted < low => (low, by),
        (_, Some((high, by))) if wanted > high => (high, by),
        _ => (wanted, None),
    };
    let mut moved = block.clone();
    for cell in &mut moved.cells {
        if line.bounds(cell.rect_mm, true) {
            cell.rect_mm[axis + 2] = at;
        } else if line.bounds(cell.rect_mm, false) {
            cell.rect_mm[axis] = at;
        }
    }
    if edge {
        *(if line.upright { &mut moved.size_mm.x } else { &mut moved.size_mm.y }) = at.abs();
    }
    match checked(moved) {
        Ok(block) => Moved { block, at, in_line: caught == Some(at), stopped_by: stopped_by.map(str::to_owned) },
        // A block its own rule refuses as it is: nothing moves.
        Err(_) => Moved { block: block.clone(), at: line.at, in_line: false, stopped_by: None },
    }
}

/// Cell `name` made `mm` wide (`width` true) or high, as far as [`move_line`] goes: by its right line, or
/// its left one at the block's right edge; its height by its top line.
pub fn set_side(block: &TitleBlock, locked: &Locks, name: &str, width: bool, mm: f64, room: Vec2) -> Option<Moved> {
    let [x0, y0, x1, y1] = named(block, name)?.rect_mm;
    let (line, to) = match (width, same(x1, 0.0)) {
        (true, false) => (line(block, X, x1, [y0, y1])?, x0 + mm),
        (true, true) => (line(block, X, x0, [y0, y1])?, x1 - mm),
        (false, _) => (line(block, Y, y1, [x0, x1])?, y0 + mm),
    };
    Some(move_line(block, locked, &line, to, 0.0, room))
}

/// `block` with each cell of `needs` at least as wide as it says, its room taken from the cells beside it: each from
/// the side that keeps the most to spare. No other cell of `needs` gets narrower than its own, and a locked one
/// keeps its size. Also the cells that stay too narrow, by name.
pub fn widen(block: &TitleBlock, locked: &Locks, needs: &BTreeMap<String, f64>) -> (TitleBlock, Vec<String>) {
    let mut out = block.clone();
    // The block itself stays as wide as it is.
    let room = Vec2::new(block.size_mm.x, f64::INFINITY);
    let short =
        |block: &TitleBlock, cell: &Cell| needs.get(&cell.name).map_or(0.0, |need| need - side(cell.rect_mm, X)).max(0.0).min(block.size_mm.x);
    // The least the others have over what they need; one that is short already may not get shorter.
    let spare = |now: &TitleBlock, was: &TitleBlock, name: &str| {
        let over = now.cells.iter().filter(|cell| cell.name != name).map(|cell| {
            let kept = named(was, &cell.name).map_or(0.0, |was| side(was.rect_mm, X));
            let need = needs.get(&cell.name).copied().unwrap_or(LEAST_WIDTH_MM).min(kept);
            side(cell.rect_mm, X) - need
        });
        over.fold(f64::INFINITY, f64::min)
    };
    let mut order: Vec<String> = block.cells.iter().filter(|cell| short(block, cell) > SAME_MM).map(|cell| cell.name.clone()).collect();
    order.sort_by(|a, b| {
        let by = |name: &String| named(block, name).map_or(0.0, |cell| short(block, cell));
        by(a).total_cmp(&by(b))
    });
    for name in &order {
        let Some(cell) = named(&out, name) else { continue };
        let ([x0, y0, x1, y1], by) = (cell.rect_mm, (short(&out, cell) / STEP_MM - SAME_MM).ceil() * STEP_MM);
        let edges = [(x0, x0 - by), (x1, x1 + by)].into_iter().filter(|(at, _)| !same(*at, 0.0) && !same(*at, -out.size_mm.x));
        let moved = edges.filter_map(|(at, to)| line(&out, X, at, [y0, y1]).map(|line| move_line(&out, locked, &line, to, 0.0, room).block));
        let wide = |to: &TitleBlock| named(to, name).is_some_and(|cell| short(to, cell) <= SAME_MM);
        let best =
            moved.filter(wide).map(|to| (spare(&to, &out, name), to)).filter(|(spare, _)| *spare >= -SAME_MM).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, to)) = best {
            out = to;
        }
    }
    let left = out.cells.iter().filter(|cell| short(&out, cell) > SAME_MM).map(|cell| cell.name.clone()).collect();
    (out, left)
}

/// Where a cell is dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A new row across the whole block: on the line between two rows at this height, or on its edge.
    Row(f64),
    Left(String),
    Right(String),
    Above(String),
    Below(String),
    /// In the place of this cell: the two swap, or one from the list puts it out.
    On(String),
    /// An empty place, all of it.
    Empty([f64; 4]),
}

/// Where a drop at `at` goes, a screen point being `point_mm` on paper: none off the block.
pub fn target(block: &TitleBlock, at: Vec2, point_mm: f64) -> Option<Place> {
    let Vec2 { x: width, y: height } = block.size_mm;
    let past = BESIDE_POINTS * point_mm;
    if at.x < -width || at.x > 0.0 || at.y < -past || at.y > height + past {
        return None;
    }
    if at.y <= 0.0 {
        return Some(Place::Row(0.0));
    }
    if at.y >= height {
        return Some(Place::Row(height));
    }
    let Some(cell) = cell_at(block, at) else {
        return Some(Place::Empty(empty_place(block, at)));
    };
    let [x0, y0, x1, y1] = cell.rect_mm;
    let on_line = (GRAB_POINTS * point_mm).min((y1 - y0) / 8.0);
    if let Some(y) = levels(block).into_iter().find(|y| (y - at.y).abs() <= on_line) {
        return Some(Place::Row(y));
    }
    let beside = (BESIDE * (x1 - x0)).min(past);
    let stacked = STACKED * (y1 - y0);
    let name = cell.name.clone();
    Some(if at.x < x0 + beside {
        Place::Left(name)
    } else if at.x > x1 - beside {
        Place::Right(name)
    } else if at.y > y1 - stacked {
        Place::Above(name)
    } else if at.y < y0 + stacked {
        Place::Below(name)
    } else {
        Place::On(name)
    })
}

/// The empty place around `at`: as wide as it goes at that height, then as high as all of that goes.
fn empty_place(block: &TitleBlock, at: Vec2) -> Rect {
    let mut rect = [-block.size_mm.x, at.y, 0.0, at.y];
    for cell in &block.cells {
        let other = cell.rect_mm;
        if other[1] < at.y && at.y < other[3] {
            if other[2] <= at.x {
                rect[0] = rect[0].max(other[2]);
            } else if other[0] >= at.x {
                rect[2] = rect[2].min(other[0]);
            }
        }
    }
    let wide = rect;
    (rect[1], rect[3]) = (0.0, block.size_mm.y);
    for cell in block.cells.iter().filter(|cell| facing(cell.rect_mm, wide, Y)) {
        let other = cell.rect_mm;
        if other[3] <= at.y {
            rect[1] = rect[1].max(other[3]);
        } else if other[1] >= at.y {
            rect[3] = rect[3].min(other[1]);
        }
    }
    rect
}

/// The heights no cell crosses, from the block's bottom to its top: the lines between its rows.
fn levels(block: &TitleBlock) -> Vec<f64> {
    let crossed = |y: f64| block.cells.iter().any(|cell| cell.rect_mm[1] < y - SAME_MM && y + SAME_MM < cell.rect_mm[3]);
    let edges = block.cells.iter().flat_map(|cell| [cell.rect_mm[1], cell.rect_mm[3]]);
    let mut levels: Vec<f64> = edges.filter(|y| !crossed(*y)).chain([0.0, block.size_mm.y]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| same(*a, *b));
    levels
}

/// The cells of `block` side by side at the height of `rect`, which is one of theirs, from the left: its
/// row, or its part of one.
fn row_of(block: &TitleBlock, rect: Rect) -> Vec<usize> {
    let level = |cell: &Cell| same(cell.rect_mm[1], rect[1]) && same(cell.rect_mm[3], rect[3]);
    let mut all: Vec<(usize, Rect)> = block.cells.iter().enumerate().filter(|(_, cell)| level(cell)).map(|(i, cell)| (i, cell.rect_mm)).collect();
    all.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
    let mut runs = all.chunk_by(|a, b| same(a.1[2], b.1[0]));
    let ours = runs.find(|run| run.iter().any(|(_, other)| same(other[0], rect[0])));
    ours.unwrap_or_default().iter().map(|(i, _)| *i).collect()
}

/// Where `cells` of `block` start and end across the paper.
fn ends(block: &TitleBlock, cells: &[usize]) -> [f64; 2] {
    let rects = cells.iter().filter_map(|i| block.cells.get(*i)).map(|cell| cell.rect_mm);
    rects.fold([f64::INFINITY, f64::NEG_INFINITY], |ends, rect| [ends[0].min(rect[0]), ends[1].max(rect[2])])
}

/// Widths that make `total` for cells now `wide`, none under its `least`: each gives by what it has to
/// spare or gets by its width, in whole steps, the widest the rest. None when their least is more.
fn shared(wide: Vec<f64>, least: &[f64], total: f64) -> Option<Vec<f64>> {
    let (sum, floor): (f64, f64) = (wide.iter().sum(), least.iter().sum());
    if same(sum, total) {
        return Some(wide);
    }
    if floor > total + SAME_MM || wide.is_empty() {
        return None;
    }
    let giving = if sum > total { (sum - total) / (sum - floor) } else { 0.0 };
    let growing = if sum > total { 1.0 } else { total / sum };
    let exact = wide.iter().zip(least).map(|(wide, least)| ((wide - (wide - least) * giving) * growing, *least));
    let mut widths: Vec<f64> = exact.map(|(exact, least)| steps(exact).max(least)).collect();
    let rest = total - widths.iter().sum::<f64>();
    if let Some(widest) = widths.iter_mut().max_by(|a, b| a.total_cmp(b)) {
        *widest += rest;
    }
    Some(widths)
}

/// Sets `cells` of `block` side by side from `x0` to `x1`: the locked ones as wide as they are, the others
/// in the widths [`shared`] gives them of the rest.
fn set_beside(block: &mut TitleBlock, locked: &Locks, cells: &[usize], [x0, x1]: [f64; 2]) -> Result<(), Refused> {
    let of = || cells.iter().filter_map(|i| block.cells.get(*i));
    let holds = |cell: &&Cell| locked.contains(&cell.name);
    let held: f64 = of().filter(holds).map(|cell| side(cell.rect_mm, X)).sum();
    let wide = of().filter(|cell| !holds(cell)).map(|cell| side(cell.rect_mm, X)).collect();
    let floor: Vec<f64> = of().filter(|cell| !holds(cell)).map(|cell| least(block, cell, X)).collect();
    let mut free = shared(wide, &floor, x1 - x0 - held).ok_or(Refused::NoRoom)?.into_iter();
    let widths: Vec<f64> = of().map(|cell| if holds(&cell) { side(cell.rect_mm, X) } else { free.next().unwrap_or_default() }).collect();
    let mut left = x0;
    for (n, (i, width)) in cells.iter().zip(widths).enumerate() {
        // The last ends where the row does, to the bit.
        let right = if n + 1 == cells.len() { x1 } else { left + width };
        if let Some(cell) = block.cells.get_mut(*i) {
            (cell.rect_mm[0], cell.rect_mm[2]) = (left, right);
        }
        left = right;
    }
    Ok(())
}

/// Makes the block `by` higher at height `y`: what is above goes up, what crosses it gets higher, and so
/// does what ends there when `ending` says so.
fn heighten(block: &mut TitleBlock, y: f64, by: f64, ending: bool) {
    for cell in &mut block.cells {
        let [_, y0, _, y1] = cell.rect_mm;
        if y0 > y - SAME_MM {
            cell.rect_mm[1] += by;
            cell.rect_mm[3] += by;
        } else if y1 > y + SAME_MM || (ending && same(y1, y)) {
            cell.rect_mm[3] += by;
        }
    }
    block.size_mm.y += by;
}

/// The block with `cell` put in at `place`, and the cell it put out, if any. `cell`'s own rectangle says
/// how wide it would like to be. `room` is what its sheet's border has for the block. A locked cell isn't
/// put out.
pub fn put(block: &TitleBlock, locked: &Locks, cell: Cell, place: &Place, room: Vec2) -> Result<(TitleBlock, Option<Cell>), Refused> {
    if let Place::On(name) = place
        && locked.contains(name)
    {
        return Err(Refused::Locked(name.clone()));
    }
    let (to, out) = put_in(block, locked, cell, place)?;
    Ok((kept(roomy(to, block, room)?, block, locked)?, out))
}

/// `to` when the block's rule takes it and it is no higher than `room`, or than it was.
fn roomy(to: TitleBlock, was: &TitleBlock, room: Vec2) -> Result<TitleBlock, Refused> {
    if to.size_mm.y > room.y.max(was.size_mm.y) + SAME_MM {
        return Err(Refused::NoRoom);
    }
    checked(to)
}

/// [`put`] before its answer is checked. A `cell` that is locked itself takes its own size, or as near as
/// `place` has.
fn put_in(block: &TitleBlock, locked: &Locks, mut cell: Cell, place: &Place) -> Result<(TitleBlock, Option<Cell>), Refused> {
    let mut to = block.clone();
    // As small as the rule takes it, whatever size it came in.
    let (width, own) = (side(cell.rect_mm, X), [side(cell.rect_mm, X), side(cell.rect_mm, Y)]);
    cell.rect_mm = [-1000.0, 0.0, 0.0, 1000.0];
    let needs = if locked.contains(&cell.name) { own } else { [least(block, &cell, X), least(block, &cell, Y)] };
    // What the cell beside it can't give.
    let floor = |host: &Cell, axis: usize| if locked.contains(&host.name) { side(host.rect_mm, axis) } else { least(block, host, axis) };
    match place {
        Place::Row(y) => {
            let rows = levels(block);
            let lowest = rows.iter().zip(rows.iter().skip(1)).map(|(a, b)| b - a).fold(f64::INFINITY, f64::min);
            let high = if block.cells.is_empty() { needs[Y] } else { needs[Y].max(lowest) };
            heighten(&mut to, *y, high, false);
            cell.rect_mm = [-block.size_mm.x, *y, 0.0, y + high];
        }
        Place::Left(name) | Place::Right(name) => {
            let (at, left) = (index(block, name)?, matches!(place, Place::Left(_)));
            let host = &block.cells[at];
            let [x0, y0, x1, y1] = host.rect_mm;
            // Half of its neighbour at most, unless it needs more.
            let wide = width.min(steps((x1 - x0) / 2.0)).max(needs[X]);
            if x1 - x0 - wide >= floor(host, X) - SAME_MM {
                let line = if left { x0 + wide } else { x1 - wide };
                let (theirs, ours) = if left { ([line, x1], [x0, line]) } else { ([x0, line], [line, x1]) };
                to.cells[at].rect_mm = [theirs[0], y0, theirs[1], y1];
                cell.rect_mm = [ours[0], y0, ours[1], y1];
            } else {
                // The neighbour alone has too little: the whole row gives.
                let mut row = row_of(block, host.rect_mm);
                let whole = ends(block, &row);
                let after = row.iter().position(|i| *i == at).ok_or(Refused::NoCell)? + usize::from(!left);
                row.insert(after, to.cells.len());
                cell.rect_mm = [-needs[X], y0, 0.0, y1];
                to.cells.push(cell);
                set_beside(&mut to, locked, &row, whole)?;
                return Ok((to, None));
            }
        }
        Place::Above(name) | Place::Below(name) => {
            let (at, above) = (index(block, name)?, matches!(place, Place::Above(_)));
            let host = &block.cells[at];
            let [x0, y0, x1, y1] = host.rect_mm;
            let floor = floor(host, Y);
            // Two cells need more than one: the rest of the row gets as high as both.
            let short = floor + needs[Y] - (y1 - y0);
            if short > SAME_MM {
                heighten(&mut to, y1, short, true);
            }
            let top = to.cells[at].rect_mm[3];
            let high = steps((top - y0) / 2.0).min(top - y0 - floor).max(needs[Y]);
            let line = if above { top - high } else { y0 + high };
            let (lower, upper) = ([x0, y0, x1, line], [x0, line, x1, top]);
            (to.cells[at].rect_mm, cell.rect_mm) = if above { (lower, upper) } else { (upper, lower) };
        }
        Place::On(name) => {
            let at = index(block, name)?;
            cell.rect_mm = block.cells[at].rect_mm;
            let out = std::mem::replace(&mut to.cells[at], cell);
            return Ok((to, Some(out)));
        }
        Place::Empty([x0, y0, x1, y1]) => {
            let short = (needs[Y] - (y1 - y0)).max(0.0);
            if short > SAME_MM {
                heighten(&mut to, *y1, short, true);
            }
            cell.rect_mm = [*x0, *y0, *x1, y1 + short];
        }
    }
    to.cells.push(cell);
    Ok((to, None))
}

/// The block with its cell `name` moved to `place`: on another cell the two swap; beside a cell of its own
/// row it goes there as wide as it is; else its room goes to a neighbour ([`remove`]) and it takes its new
/// place as one put in does. A locked cell goes only where it keeps its size.
pub fn move_cell(block: &TitleBlock, locked: &Locks, name: &str, place: &Place, room: Vec2) -> Result<TitleBlock, Refused> {
    let at = index(block, name)?;
    let mut to = block.clone();
    match place {
        Place::Left(host) | Place::Right(host) | Place::Above(host) | Place::Below(host) | Place::On(host) if host == name => {
            return Ok(to);
        }
        Place::On(host) => {
            let host = index(block, host)?;
            (to.cells[at].rect_mm, to.cells[host].rect_mm) = (block.cells[host].rect_mm, block.cells[at].rect_mm);
            return kept(checked(to)?, block, locked);
        }
        Place::Left(host) | Place::Right(host) => {
            let host = index(block, host)?;
            let mut row = row_of(block, block.cells[at].rect_mm);
            if row.contains(&host) {
                let whole = ends(block, &row);
                row.retain(|i| *i != at);
                let slot = row.iter().position(|i| *i == host).ok_or(Refused::NoCell)?;
                row.insert(slot + usize::from(matches!(place, Place::Right(_))), at);
                set_beside(&mut to, locked, &row, whole)?;
                return checked(to);
            }
        }
        _ => {}
    }
    // Put in under a name no cell has, so that the old one can then be taken out by its own.
    let new = Cell { name: free_name(|name| named(block, name).is_some()), ..block.cells[at].clone() };
    let under = new.name.clone();
    let mut held = locked.clone();
    if held.remove(name) {
        held.insert(under.clone());
    }
    let (with, _) = put_in(block, &held, new, place)?;
    let (mut to, _) = taken_out(&with, &held, name)?;
    // The order cells are kept in is the one Tab goes in: it keeps its place there, and its name.
    let last = index(&to, &under)?;
    let moved = Cell { name: name.to_owned(), ..to.cells.remove(last) };
    to.cells.insert(at.min(to.cells.len()), moved);
    kept(roomy(to, block, room)?, block, locked)
}

/// The block without its cell `name`, and that cell as it was. Its room goes to the cells on its left
/// that share its whole side, else on its right, below or above; a row of one cell goes and the block
/// gets lower. Locked neighbours slide along the row and its other cells take the room; with none, the place
/// stays empty. Refused when a locked cell would have to get higher for the block's outline ([`settled`]).
pub fn remove(block: &TitleBlock, locked: &Locks, name: &str) -> Result<(TitleBlock, Cell), Refused> {
    let (to, cell) = taken_out(block, locked, name)?;
    // Its last cell can go: the rule wants one, and OK says so.
    let to = if to.cells.is_empty() { to } else { checked(to)? };
    Ok((kept(to, block, locked)?, cell))
}

/// [`remove`] before the locks are asked.
fn taken_out(block: &TitleBlock, locked: &Locks, name: &str) -> Result<(TitleBlock, Cell), Refused> {
    let at = index(block, name)?;
    let mut to = block.clone();
    let cell = to.cells.remove(at);
    fill(&mut to, locked, cell.rect_mm);
    Ok((settled(to), cell))
}

/// `block` with its top or its bottom row, or both, a step higher when its rule wants that: a row that
/// was inside it now lies on its outline, whose line is thicker.
fn settled(block: TitleBlock) -> TitleBlock {
    let rows = levels(&block);
    let (Some(first), Some(last)) = (rows.get(1).copied(), rows.last().copied()) else { return block };
    let ways: [&[f64]; 4] = [&[], &[last], &[first], &[last, first]];
    let higher = |ways: &[f64]| {
        let mut to = block.clone();
        for y in ways {
            heighten(&mut to, *y, STEP_MM, true);
        }
        to
    };
    ways.into_iter().map(higher).find(|to| to.validate().is_ok()).unwrap_or(block)
}

/// Gives the empty place `hole` of `block` to its neighbours, or takes it out as a row ([`remove`]).
fn fill(block: &mut TitleBlock, locked: &Locks, hole: Rect) {
    if same(side(hole, X), block.size_mm.x) {
        // The last cell leaves its place empty: a block has a size.
        if !block.cells.is_empty() {
            let high = side(hole, Y);
            for cell in block.cells.iter_mut().filter(|cell| cell.rect_mm[1] > hole[3] - SAME_MM) {
                // On the row below exactly: a rounding under it would be an overlap.
                cell.rect_mm[1] = if same(cell.rect_mm[1], hole[3]) { hole[1] } else { cell.rect_mm[1] - high };
                cell.rect_mm[3] -= high;
            }
            block.size_mm.y -= high;
        }
        return;
    }
    // Their side on the hole, by its place in a rectangle: the left ones' right side first.
    for (axis, theirs) in [(X, X + 2), (X, X), (Y, Y + 2), (Y, Y)] {
        let (other, facing_it) = (1 - axis, if theirs == axis { axis + 2 } else { axis });
        let shares = |cell: &&mut Cell| {
            let rect = cell.rect_mm;
            same(rect[theirs], hole[facing_it]) && rect[other] > hole[other] - SAME_MM && rect[other + 2] < hole[other + 2] + SAME_MM
        };
        let neighbours: Vec<&mut Cell> = block.cells.iter_mut().filter(shares).collect();
        let shared: f64 = neighbours.iter().map(|cell| side(cell.rect_mm, other)).sum();
        if same(shared, side(hole, other)) && !neighbours.iter().any(|cell| locked.contains(&cell.name)) {
            for cell in neighbours {
                cell.rect_mm[theirs] = hole[theirs];
            }
            return;
        }
        // Its row on both sides, once neither side takes it alone: the locked ones slide.
        if axis == X && theirs == X && !locked.is_empty() {
            let level = |rect: Rect| same(rect[1], hole[1]) && same(rect[3], hole[3]);
            let run = |ends: fn(Rect) -> f64, at: f64| {
                let next = block.cells.iter().find(|cell| level(cell.rect_mm) && same(ends(cell.rect_mm), at));
                next.map(|cell| row_of(block, cell.rect_mm)).unwrap_or_default()
            };
            let row = [run(|rect| rect[2], hole[0]), run(|rect| rect[0], hole[2])].concat();
            let [left, right] = ends(block, &row);
            if set_beside(block, locked, &row, [left.min(hole[0]), right.max(hole[2])]).is_ok() {
                return;
            }
        }
    }
}

/// The uppermost height inside cell `name` where a line beside it ends on it: there it covers more than
/// one row.
pub fn covers(block: &TitleBlock, name: &str) -> Option<f64> {
    let [x0, y0, x1, y1] = named(block, name)?.rect_mm;
    let touching = block.cells.iter().filter(|cell| same(cell.rect_mm[2], x0) || same(cell.rect_mm[0], x1));
    let inside = touching.flat_map(|cell| [cell.rect_mm[1], cell.rect_mm[3]]).filter(|y| y0 + SAME_MM < *y && *y < y1 - SAME_MM);
    inside.max_by(f64::total_cmp)
}

/// The block with its cell `name` as high as its row and the one above it (`up` true) or below together,
/// that row's cells moved together beside it.
pub fn cover(block: &TitleBlock, locked: &Locks, name: &str, up: bool) -> Result<TitleBlock, Refused> {
    let at = index(block, name)?;
    if locked.contains(name) {
        return Err(Refused::Locked(name.to_owned()));
    }
    let ours = block.cells[at].rect_mm;
    let [x0, y0, x1, y1] = ours;
    let next_to = |cell: &&Cell| {
        let rect = cell.rect_mm;
        facing(rect, ours, Y) && if up { same(rect[1], y1) } else { same(rect[3], y0) }
    };
    let over = block.cells.iter().find(next_to).ok_or(Refused::NoRoom)?.rect_mm;
    let row = row_of(block, over);
    let [left, right] = ends(block, &row);
    // The row must go all the way across it: cells of two heights can't both make way.
    if left > x0 + SAME_MM || right < x1 - SAME_MM {
        return Err(Refused::NoRoom);
    }
    let middle = |block: &TitleBlock, i: usize| block.cells.get(i).map_or(0.0, |cell| (cell.rect_mm[0] + cell.rect_mm[2]) / 2.0);
    let mut best: Option<(f64, TitleBlock)> = None;
    for split in 0..=row.len() {
        let (to_left, to_right) = row.split_at(split);
        // Each side with room gets cells, and only that.
        if to_left.is_empty() != same(left, x0) || to_right.is_empty() != same(right, x1) {
            continue;
        }
        let mut to = block.clone();
        let sides = [(to_left, [left, x0]), (to_right, [x1, right])];
        if sides.into_iter().filter(|(cells, _)| !cells.is_empty()).any(|(cells, at)| set_beside(&mut to, locked, cells, at).is_err()) {
            continue;
        }
        to.cells[at].rect_mm = if up { [x0, y0, x1, over[3]] } else { [x0, over[1], x1, y1] };
        // The way that moves them least.
        let moved: f64 = row.iter().map(|i| (middle(&to, *i) - middle(block, *i)).abs()).sum();
        if best.as_ref().is_none_or(|(least, _)| moved < *least) && to.validate().is_ok() {
            best = Some((moved, to));
        }
    }
    best.map(|(_, block)| block).ok_or(Refused::NoRoom)
}

/// The block with its cell `name`, which [`covers`] more than one row, without the uppermost: that goes to
/// the cells beside it.
pub fn uncover(block: &TitleBlock, locked: &Locks, name: &str) -> Result<TitleBlock, Refused> {
    let line = covers(block, name).ok_or(Refused::NoCell)?;
    let at = index(block, name)?;
    let [x0, y0, x1, y1] = block.cells[at].rect_mm;
    let mut to = block.clone();
    to.cells[at].rect_mm = [x0, y0, x1, line];
    fill(&mut to, locked, [x0, line, x1, y1]);
    kept(checked(to)?, block, locked)
}

/// The block with the row of its cell `name` and the one above it (`up` true) or below in each other's
/// place: rows that a cell covers move together. None at the block's edge, and where a locked cell would
/// have to get higher for the block's outline ([`settled`]).
pub fn move_row(block: &TitleBlock, locked: &Locks, name: &str, up: bool) -> Option<TitleBlock> {
    let bottom = named(block, name)?.rect_mm[1];
    let rows = levels(block);
    let row = rows.iter().rposition(|y| *y < bottom + SAME_MM)?;
    let lower = if up { row } else { row.checked_sub(1)? };
    let (a, b, c) = (*rows.get(lower)?, *rows.get(lower + 1)?, *rows.get(lower + 2)?);
    let mut to = block.clone();
    for cell in &mut to.cells {
        let y = cell.rect_mm[1];
        if y < a - SAME_MM || y > c - SAME_MM {
            continue;
        }
        let by = if y < b - SAME_MM { c - b } else { a - b };
        cell.rect_mm[1] += by;
        cell.rect_mm[3] += by;
    }
    kept(checked(settled(to)).ok()?, block, locked).ok()
}

#[cfg(test)]
#[path = "title_block_layout_tests.rs"]
mod tests;
