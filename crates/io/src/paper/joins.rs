//! Which of a prepared scene's strokes the writers draw as one path (#32545): solid strokes of one
//! group that meet end to end at a corner become one path with a mitred join, so no round end pokes
//! past the corner and none overlaps another there. The rule and its maths are cad-geom's
//! ([`stroke_joins`]); this reads a scene into it and puts the chains it gives on a writer's grid.
//!
//! - Strokes may join only within one run of a group's strokes (a fill, text or a picture between
//!   them parts them), and only open, solid ones of one width, bit for bit. Their ends meet within
//!   [`EPS`], the scene's own meeting test. A dashed stroke joins nothing and is drawn as before.
//! - Round caps and round joins stay the rule for every stroke and every free end (`geom::paper`'s
//!   notes): only the joins between a chain's strokes are mitred, within
//!   [`stroke_joins::MITRE_LIMIT`].
//! - A chain is drawn once, where its last stroke stands in the group: its other strokes move up to
//!   it, past any dashed stroke between them (a visible edge over a hidden one).
//! - On a writer's grid ([`drawn_groups`]) the chain's paths go end to end, each run the way the
//!   chain goes. Two that don't meet exactly there (ends within [`EPS`] that round apart) part, and
//!   the parting is counted. A chain that is still one loop is closed, its closing line left to the
//!   writer's close as the grid leaves it; one that parts is drawn open from a parting.
//! - A group whose grid items don't match its scene items one to one is drawn as the grid has it.
//! - The scene itself is unchanged: picking, the scene's JSON and every other reader still see one
//!   stroke for each edge.

use cad_geom::stroke_joins::{self, Chain, StrokeEnds};
use cad_values::Seg2;
use solidcraft_geom::EPS;
use solidcraft_geom::paper::{GridGroup, GridItem, GridPath, GridPoint, Group, Item, ObjectKind, OnGrid, Piece, Prepared};
use solidcraft_geom::prelude::*;

use super::Shape;

/// Each group's chains, in the scene's group order, each stroke by its index among its group's
/// items.
pub(super) fn chains(scene: &Prepared) -> Vec<Vec<Chain>> {
    scene.groups().iter().map(group_chains).collect()
}

/// The chains of one group's strokes, run by run.
fn group_chains(group: &Group) -> Vec<Chain> {
    let mut chains = Vec::new();
    // The run's open solid strokes: their items and their ends.
    let (mut items, mut ends) = (Vec::new(), Vec::new());
    for (at, item) in group.items.iter().enumerate() {
        match item {
            Item::Stroke { path, closed: false, width_mm, pattern: None } => {
                let (Some(first), Some(last)) = (path.first(), path.last()) else { continue };
                items.push(at);
                ends.push(StrokeEnds {
                    key: width_mm.to_bits(),
                    start: first.start().into(),
                    start_dir: first.start_tangent().into(),
                    end: last.end().into(),
                    end_dir: last.end_tangent().into(),
                    smooth: stroke_joins::smooth(path),
                });
            }
            Item::Stroke { .. } => {}
            Item::Fill { .. } | Item::Text(_) | Item::Picture(_) => join_run(&mut items, &mut ends, &mut chains),
        }
    }
    join_run(&mut items, &mut ends, &mut chains);
    chains
}

/// The chains of one run's strokes, each by its item, onto `chains`; the run is emptied.
fn join_run(items: &mut Vec<usize>, ends: &mut Vec<StrokeEnds>, chains: &mut Vec<Chain>) {
    for chain in stroke_joins::chains(ends, EPS) {
        let strokes = chain.strokes.iter().filter_map(|&(k, reversed)| items.get(k).map(|&at| (at, reversed))).collect();
        chains.push(Chain { strokes, closed: chain.closed });
    }
    items.clear();
    ends.clear();
}

/// Where one of a group's items is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// As it is.
    Alone,
    /// Chain `n` (an index into the group's chains) is drawn here: its last stroke.
    Chain(usize),
    /// In a chain drawn at another item.
    Joined,
}

/// Where each of a group's `items` is drawn, given its `chains` and which of them are `kept`.
pub(super) fn places(items: usize, chains: &[Chain], kept: impl Fn(&Chain) -> bool) -> Vec<Place> {
    let mut places = vec![Place::Alone; items];
    let fits = |chain: &Chain| chain.strokes.iter().all(|&(at, _)| at < items);
    for (n, chain) in chains.iter().enumerate().filter(|(_, chain)| fits(chain) && kept(chain)) {
        let Some(last) = chain.strokes.iter().map(|&(at, _)| at).max() else { continue };
        for &(at, _) in &chain.strokes {
            if let Some(place) = places.get_mut(at) {
                *place = if at == last { Place::Chain(n) } else { Place::Joined };
            }
        }
    }
    places
}

/// The pieces of `chain`'s strokes in `group` end to end, each run the way the chain goes: what a
/// writer of the scene's own curves (DXF) draws as one path. `None` unless each is a stroke there.
pub(super) fn joined_path(group: &Group, chain: &Chain) -> Option<Vec<Seg2>> {
    let mut segs = Vec::new();
    for &(at, reversed) in &chain.strokes {
        let Some(Item::Stroke { path, .. }) = group.items.get(at) else { return None };
        if reversed {
            segs.extend(path.iter().rev().map(Seg2Geom::reversed));
        } else {
            segs.extend_from_slice(path);
        }
    }
    Some(segs)
}

/// What a writer draws for one item of a group on its grid.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Mark<'a> {
    /// An item as the grid has it.
    Item(&'a GridItem),
    /// Solid strokes `width` steps wide joined into one path, mitred where they meet.
    Joined { width: i64, path: GridPath },
}

impl From<&Mark<'_>> for Shape {
    fn from(mark: &Mark<'_>) -> Self {
        match mark {
            Mark::Item(item) => Shape::from(*item),
            Mark::Joined { .. } => Shape::Stroke { dashes: None },
        }
    }
}

/// A group on a writer's grid as it is drawn: its kind, and its marks in paint order.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawn<'a> {
    pub kind: ObjectKind,
    pub marks: Vec<Mark<'a>>,
}

/// A group drawn as the grid has it, every item as it is.
impl<'a> From<&'a GridGroup> for Drawn<'a> {
    fn from(group: &'a GridGroup) -> Self {
        Drawn { kind: group.kind, marks: group.items.iter().map(Mark::Item).collect() }
    }
}

/// Every group of `on`, the grid of `scene`, as it is drawn with `scene`'s chains, and how many
/// joints parted on the grid.
pub(super) fn drawn_groups<'a>(scene: &Prepared, on: &'a OnGrid) -> (Vec<Drawn<'a>>, usize) {
    let chains = chains(scene);
    let mut parted = 0;
    let groups = on
        .groups
        .iter()
        .enumerate()
        .map(|(g, grid)| match (scene.groups().get(g), chains.get(g)) {
            (Some(group), Some(chains)) => drawn(group, chains, grid, &mut parted),
            _ => Drawn::from(grid),
        })
        .collect();
    (groups, parted)
}

/// `grid`, the grid of `group`, drawn with its `chains`; each joint that parts on the grid counted
/// in `parted`.
fn drawn<'a>(group: &Group, chains: &[Chain], grid: &'a GridGroup, parted: &mut usize) -> Drawn<'a> {
    if grid.items.len() != group.items.len() {
        return Drawn::from(grid);
    }
    let solid = |at: usize| matches!(grid.items.get(at), Some(GridItem::Stroke { dashes: None, path, .. }) if !path.closed);
    let places = places(grid.items.len(), chains, |chain| chain.strokes.iter().all(|&(at, _)| solid(at)));
    let mut marks = Vec::with_capacity(grid.items.len());
    for (item, place) in grid.items.iter().zip(&places) {
        match place {
            Place::Alone => marks.push(Mark::Item(item)),
            Place::Chain(n) => {
                if let Some(chain) = chains.get(*n) {
                    joined(chain, grid, &mut marks, parted);
                }
            }
            Place::Joined => {}
        }
    }
    Drawn { kind: grid.kind, marks }
}

/// Where `path` ends.
fn end(path: &GridPath) -> GridPoint {
    path.pieces.last().map_or(path.start, Piece::to)
}

/// `path` run from its end to its start: the pieces in reverse order, each to the point the one
/// before it ended at; an arc turns the other way and a cubic's controls swap.
fn reversed(path: &GridPath) -> GridPath {
    let pieces = path
        .pieces
        .iter()
        .enumerate()
        .rev()
        .map(|(i, piece)| {
            let from = if i == 0 { path.start } else { path.pieces.get(i - 1).map_or(path.start, Piece::to) };
            match *piece {
                Piece::Line { .. } => Piece::Line { to: from },
                Piece::Arc { radius, clockwise, .. } => Piece::Arc { radius, clockwise: !clockwise, to: from },
                Piece::Cubic { c1, c2, .. } => Piece::Cubic { c1: c2, c2: c1, to: from },
                Piece::Quadratic { c, .. } => Piece::Quadratic { c, to: from },
            }
        })
        .collect();
    GridPath { start: end(path), pieces, closed: path.closed }
}

/// `chain`'s strokes on `grid` (each a solid stroke, as [`drawn`] checks) as marks onto `marks`:
/// joined where they meet exactly, a stroke left on its own drawn as it is. Each joint that parts
/// is counted in `parted`.
fn joined<'a>(chain: &Chain, grid: &'a GridGroup, marks: &mut Vec<Mark<'a>>, parted: &mut usize) {
    let strokes: Vec<(&GridItem, i64, GridPath)> = chain
        .strokes
        .iter()
        .filter_map(|&(at, reversed_here)| match grid.items.get(at) {
            Some(item @ GridItem::Stroke { width, path, .. }) => Some((item, *width, if reversed_here { reversed(path) } else { path.clone() })),
            _ => None,
        })
        .collect();
    let meet = |a: &GridPath, b: &GridPath| end(a) == b.start;
    let partings = strokes.iter().zip(strokes.iter().skip(1)).filter(|(a, b)| !meet(&a.2, &b.2)).count();
    let closes = chain.closed && strokes.last().zip(strokes.first()).is_some_and(|(last, first)| meet(&last.2, &first.2));
    *parted += partings + usize::from(chain.closed && !closes);
    // A loop that parts is drawn open from its first parting, so its closing joint joins too.
    let start = match strokes.iter().zip(strokes.iter().skip(1)).position(|(a, b)| !meet(&a.2, &b.2)) {
        Some(i) if closes => i + 1,
        _ => 0,
    };
    // The part being joined: its first stroke, width, path so far and how many strokes it holds.
    let mut part: Option<(&GridItem, i64, GridPath, usize)> = None;
    for &(item, width, ref path) in strokes.iter().skip(start).chain(strokes.iter().take(start)) {
        match &mut part {
            Some((_, _, so_far, members)) if meet(so_far, path) => {
                so_far.pieces.extend_from_slice(&path.pieces);
                *members += 1;
            }
            _ => {
                if let Some(done) = part.take() {
                    marks.push(mark(done));
                }
                part = Some((item, width, path.clone(), 1));
            }
        }
    }
    if let Some((item, width, mut path, members)) = part {
        if closes && partings == 0 {
            path.closed = true;
            // The closing line is the writer's close, as the grid leaves it.
            if matches!(path.pieces.last(), Some(Piece::Line { to }) if *to == path.start) && path.pieces.len() > 1 {
                path.pieces.pop();
            }
        }
        marks.push(mark((item, width, path, members)));
    }
}

/// A part of a chain as a mark: joined when it holds more than one stroke, else the stroke as it is.
fn mark<'a>((item, width, path, members): (&'a GridItem, i64, GridPath, usize)) -> Mark<'a> {
    if members > 1 { Mark::Joined { width, path } } else { Mark::Item(item) }
}

#[cfg(test)]
#[path = "joins_tests.rs"]
mod tests;
