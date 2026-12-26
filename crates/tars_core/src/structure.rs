//! What blocks may hold, and repairs for blocks that break those rules.
//!
//! Columns only hold columns, tables only hold rows of cells, and captions only
//! exist under what they describe. An edit never has to keep these rules by
//! itself, because every edit ends with [`tidy`].

use crate::{Block, BlockKind, Span, Table, TextKind};

/// A block with what is inside it, with depths left out.
struct Tree {
    block: Block,
    inside: Vec<Tree>,
}

impl Tree {
    const fn leaf(block: Block) -> Self {
        Self {
            block,
            inside: Vec::new(),
        }
    }
}

/// Whether a block needs more than the right depth.
pub(crate) const fn is_special(block: &Block) -> bool {
    match &block.kind {
        BlockKind::Text { kind, .. } => kind.is_part() || matches!(kind, TextKind::Code { .. }),
        BlockKind::Columns
        | BlockKind::Column { .. }
        | BlockKind::Table(_)
        | BlockKind::Row
        | BlockKind::Synced { .. }
        | BlockKind::Media(_)
        | BlockKind::Embed(_) => true,
        BlockKind::Divider
        | BlockKind::Page { .. }
        | BlockKind::Contents
        | BlockKind::Breadcrumb
        | BlockKind::Bookmark(_)
        | BlockKind::Equation(_)
        | BlockKind::Button(_)
        | BlockKind::Unknown { .. } => false,
    }
}

/// The nearest blocks that follow every rule. The first one has depth 0.
pub(crate) fn tidy(blocks: &[Block]) -> Vec<Block> {
    let trees = settle(grow(blocks), false);
    let mut out = Vec::with_capacity(blocks.len());
    flatten(trees, 0, &mut out);
    out
}

fn grow(blocks: &[Block]) -> Vec<Tree> {
    let mut trees = Vec::new();
    let mut index = 0;
    while let Some(block) = blocks.get(index) {
        let end = blocks[index + 1..]
            .iter()
            .position(|next| next.depth <= block.depth)
            .map_or(blocks.len(), |inside| index + 1 + inside);
        trees.push(Tree {
            block: block.clone(),
            inside: grow(&blocks[index + 1..end]),
        });
        index = end;
    }
    trees
}

fn flatten(trees: Vec<Tree>, depth: usize, out: &mut Vec<Block>) {
    for tree in trees {
        out.push(tree.block.at_depth(depth));
        flatten(tree.inside, depth + 1, out);
    }
}

/// Repairs blocks in a place where any block may be.
fn settle(trees: Vec<Tree>, in_synced: bool) -> Vec<Tree> {
    let mut out = Vec::with_capacity(trees.len());
    for mut tree in trees {
        if tree.block.has_caption() {
            settle_caption(tree, in_synced, &mut out);
            continue;
        }
        match &mut tree.block.kind {
            BlockKind::Columns => settle_columns(tree, in_synced, &mut out),
            BlockKind::Table(_) => settle_table(tree, in_synced, &mut out),
            BlockKind::Column { .. } | BlockKind::Row => out.extend(settle(tree.inside, in_synced)),
            // Synced blocks inside others could end up inside themselves.
            BlockKind::Synced { .. } if in_synced => out.extend(settle(tree.inside, true)),
            BlockKind::Synced { .. } => {
                tree.inside = settle(tree.inside, true);
                if tree.inside.is_empty() {
                    tree.inside.push(Tree::leaf(Block::paragraph("")));
                }
                out.push(tree);
            }
            BlockKind::Text { kind, .. } if kind.is_part() => {
                *kind = TextKind::Paragraph;
                tree.inside = settle(tree.inside, in_synced);
                out.push(tree);
            }
            BlockKind::Text { .. }
            | BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => {
                let inside = settle(tree.inside, in_synced);
                if tree.block.accepts_children() {
                    tree.inside = inside;
                    out.push(tree);
                } else {
                    out.push(Tree::leaf(tree.block));
                    out.extend(inside);
                }
            }
        }
    }
    out
}

/// Keeps one caption, and puts everything else below.
fn settle_caption(mut tree: Tree, in_synced: bool, out: &mut Vec<Tree>) {
    let mut inside = std::mem::take(&mut tree.inside).into_iter();
    let mut below = Vec::new();
    for mut child in inside.by_ref() {
        if child.block.text_kind() == Some(&TextKind::Caption) && tree.inside.is_empty() {
            below.append(&mut child.inside);
            tree.inside.push(child);
        } else {
            below.push(child);
        }
    }
    out.push(tree);
    out.extend(settle(below, in_synced));
}

fn settle_columns(mut tree: Tree, in_synced: bool, out: &mut Vec<Tree>) {
    let mut columns: Vec<Tree> = Vec::with_capacity(tree.inside.len());
    for child in tree.inside {
        let mut column = if matches!(child.block.kind, BlockKind::Column { .. }) {
            child
        } else {
            Tree {
                block: Block::new(BlockKind::Column { share: SHARE }),
                inside: vec![child],
            }
        };
        column.inside = settle(column.inside, in_synced);
        // A column goes away with the last block in it.
        if !column.inside.is_empty() {
            columns.push(column);
        }
    }
    if columns.len() > 1 {
        tree.inside = columns;
        out.push(tree);
    } else {
        out.extend(columns.into_iter().flat_map(|column| column.inside));
    }
}

/// The share of a column that is as wide as it would be by default.
pub(crate) const SHARE: u32 = 1000;

fn settle_table(mut tree: Tree, in_synced: bool, out: &mut Vec<Tree>) {
    let BlockKind::Table(table) = &mut tree.block.kind else {
        return;
    };
    // What a table can't hold goes below it, so nothing is lost.
    let mut below = Vec::new();
    let mut rows = Vec::with_capacity(tree.inside.len());
    for child in tree.inside {
        let mut row = if matches!(child.block.kind, BlockKind::Row) {
            child
        } else if child.block.text().is_some() {
            Tree {
                block: Block::new(BlockKind::Row),
                inside: vec![child],
            }
        } else {
            below.push(child);
            continue;
        };
        let mut cells = Vec::with_capacity(row.inside.len());
        for mut cell in row.inside {
            if let Some(kind) = cell.block.text_kind_mut() {
                if !matches!(kind, TextKind::Cell(_)) {
                    *kind = TextKind::Cell(Span::ONE);
                }
                below.append(&mut cell.inside);
                cells.push(cell);
            } else {
                below.push(cell);
            }
        }
        row.inside = cells;
        rows.push(row);
    }
    if !rows.is_empty() {
        let columns = rows
            .iter()
            .map(|row| row.inside.len())
            .max()
            .unwrap_or_default()
            .max(table.widths.len())
            .max(1);
        table.widths.resize(columns, Table::COLUMN_WIDTH);
        for row in &mut rows {
            row.inside
                .resize_with(columns, || Tree::leaf(Block::cell("")));
        }
        settle_spans(&mut rows, columns);
        tree.inside = rows;
        out.push(tree);
    }
    out.extend(settle(below, in_synced));
}

/// Merged cells must be inside the table and not on top of each other.
fn settle_spans(rows: &mut [Tree], columns: usize) {
    let height = rows.len();
    let mut covered = vec![false; height * columns];
    for (row, tree) in rows.iter_mut().enumerate() {
        for (column, cell) in tree.inside.iter_mut().enumerate() {
            let Some(TextKind::Cell(span)) = cell.block.text_kind_mut() else {
                continue;
            };
            if *span == Span::ONE {
                continue;
            }
            span.columns = span.columns.clamp(1, columns - column);
            span.rows = span.rows.clamp(1, height - row);
            let covers = |covered: &[bool]| {
                (row..row + span.rows)
                    .flat_map(|row| (column..column + span.columns).map(move |c| row * columns + c))
                    .any(|cell| covered[cell])
            };
            if covers(&covered) {
                *span = Span::ONE;
                continue;
            }
            for row in row..row + span.rows {
                covered[row * columns + column..][..span.columns].fill(true);
            }
        }
    }
}
