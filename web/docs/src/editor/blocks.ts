/*
 * A small copy of how Tars edits blocks, for the examples that can be tried. The
 * rules are those of `crates/tars_core/src/commands.rs` and `shortcut.rs`. Blocks
 * are an ordered list in which each has a depth, as in Tars.
 */

export type Kind =
    | "text"
    | "h1"
    | "h2"
    | "h3"
    | "bullet"
    | "number"
    | "todo"
    | "toggle"
    | "quote"
    | "callout"
    | "divider";

export interface Block {
    readonly id: number;
    readonly kind: Kind;
    readonly text: string;
    readonly depth: number;
    /** Only for to-dos. */
    readonly checked: boolean;
    /** Only for toggles. */
    readonly open: boolean;
}

export type Blocks = readonly Block[];

export interface Cursor {
    readonly id: number;
    readonly offset: number;
}

export interface Edit {
    readonly blocks: Blocks;
    readonly cursor: Cursor;
}

const START: Omit<Block, "id"> = {checked: false, depth: 0, kind: "text", open: true, text: ""};

/** Blocks for an example, with IDs in order. */
export function makeBlocks(...blocks: Partial<Omit<Block, "id">>[]): Blocks {
    return blocks.map((block, index) => ({...START, ...block, id: index + 1}));
}

const isList = (kind: Kind) => ["bullet", "number", "todo", "toggle"].includes(kind);

/** The kind of a new item after this one. */
const nextItem = (kind: Kind): Kind => (isList(kind) ? kind : "text");

const nextId = (blocks: Blocks) => Math.max(0, ...blocks.map(({id}) => id)) + 1;

function at(blocks: Blocks, index: number): Block {
    const block = blocks[index];

    if (!block) throw new RangeError(`There is no block ${index}.`);

    return block;
}

/** Where the block and everything inside it ends. */
function subtreeEnd(blocks: Blocks, index: number): number {
    const {depth} = at(blocks, index);
    const end = blocks.findIndex((block, other) => other > index && block.depth <= depth);

    return end === -1 ? blocks.length : end;
}

const hasChildren = (blocks: Blocks, index: number) => subtreeEnd(blocks, index) > index + 1;

const isClosed = (blocks: Blocks, index: number) => {
    const {kind, open} = at(blocks, index);

    return kind === "toggle" && !open;
};

function previousSibling(blocks: Blocks, index: number): number {
    const {depth} = at(blocks, index);
    const above = blocks.findLastIndex((block, other) => other < index && block.depth <= depth);

    return blocks[above]?.depth === depth ? above : -1;
}

function nextSibling(blocks: Blocks, index: number): number {
    const next = subtreeEnd(blocks, index);

    return blocks[next]?.depth === at(blocks, index).depth ? next : -1;
}

/** Which blocks can be seen. Those in a closed toggle can't. */
export function shownBlocks(blocks: Blocks): number[] {
    const shown: number[] = [];

    for (let index = 0; index < blocks.length;) {
        shown.push(index);
        index = isClosed(blocks, index) ? subtreeEnd(blocks, index) : index + 1;
    }

    return shown;
}

/** The place of a numbered item in its list, from 1. */
export function numberOf(blocks: Blocks, index: number): number {
    let count = 1;

    for (
        let above = previousSibling(blocks, index);
        above !== -1 && at(blocks, above).kind === "number";
        above = previousSibling(blocks, above)
    ) {
        count += 1;
    }

    return count;
}

const replace = (blocks: Blocks, index: number, change: Partial<Block>): Blocks =>
    blocks.map((block, other) => (other === index ? {...block, ...change} : block));

/** No block may be more than one level deeper than the one above it. */
function repair(blocks: Blocks): Blocks {
    let above = -1;

    return blocks.map((block) => {
        above = Math.min(block.depth, above + 1);

        return above === block.depth ? block : {...block, depth: above};
    });
}

function shift(blocks: Blocks, index: number, by: number): Blocks {
    const end = subtreeEnd(blocks, index);

    return repair(
        blocks.map((block, other) =>
            other >= index && other < end
                ? {...block, depth: Math.max(0, block.depth + by)}
                : block,
        ),
    );
}

const TYPED: Record<string, Kind> = {
    "#": "h1",
    "##": "h2",
    "###": "h3",
    "*": "bullet",
    "+": "bullet",
    "-": "bullet",
    "1.": "number",
    "a.": "number",
    "i.": "number",
    ">": "toggle",
    '"': "quote",
};

/** The kind that was just finished by typing, such as `# ` or `[]`. */
export function findShortcut(block: Block, offset: number): Kind | null {
    const before = block.text.slice(0, offset);

    if (["h1", "h2", "h3", "callout"].includes(block.kind)) return null;
    let kind: Kind | undefined;

    if (before === "---" && block.text === before) kind = "divider";
    else if (before === "[]") kind = "todo";
    else if (before.endsWith(" ")) kind = TYPED[before.slice(0, -1)];

    return kind === undefined || kind === block.kind ? null : kind;
}

/** Turns what was typed before `offset` into a kind of block. */
export function applyShortcut(blocks: Blocks, index: number, offset: number, kind: Kind): Edit {
    const block = at(blocks, index);

    return insertNew(blocks, index, {end: offset, start: 0}, kind, block.text.length > offset);
}

/**
 * Replaces typed text, such as `/todo`, with a new block. An empty block becomes
 * the new one. Otherwise it goes below, unless the typed text was in front.
 */
export function insertNew(
    blocks: Blocks,
    index: number,
    typed: {start: number; end: number},
    kind: Kind,
    isInFront = typed.start === 0,
): Edit {
    const block = at(blocks, index);
    const text = block.text.slice(0, typed.start) + block.text.slice(typed.end);
    const rest = replace(blocks, index, {text});
    const id = nextId(blocks);

    if (kind === "divider") {
        const divider: Block = {...START, depth: block.depth, id, kind};

        if (text === "") {
            // The empty block moves below the new one.
            const below = replace(rest, index, {kind: "text"});

            return {blocks: below.toSpliced(index, 0, divider), cursor: {id: block.id, offset: 0}};
        }
        const below: Block = {...START, depth: block.depth, id: id + 1};

        return {
            blocks: rest.toSpliced(subtreeEnd(rest, index), 0, divider, below),
            cursor: {id: below.id, offset: 0},
        };
    }
    if (text === "" || isInFront) return turnInto(rest, index, kind, 0);

    const [place, depth] = isClosed(rest, index)
        ? [subtreeEnd(rest, index), block.depth]
        : [index + 1, block.depth + (hasChildren(rest, index) ? 1 : 0)];

    return {
        blocks: rest.toSpliced(place, 0, {...START, depth, id, kind}),
        cursor: {id, offset: 0},
    };
}

/** A block that is of this kind already stays as it is. */
export function turnInto(blocks: Blocks, index: number, kind: Kind, offset: number): Edit {
    const block = at(blocks, index);
    const cursor = {id: block.id, offset};

    return block.kind === kind
        ? {blocks, cursor}
        : {blocks: replace(blocks, index, {checked: false, kind, open: true}), cursor};
}

/** What Enter does. */
export function split(blocks: Blocks, index: number, offset: number): Edit {
    const block = at(blocks, index);
    const {depth, kind, text} = block;
    const stay = {id: block.id, offset: 0};

    if (text === "") {
        // Enter in an empty item leaves the list, one level at a time.
        if (depth > 0 && (isList(kind) || nextSibling(blocks, index) === -1)) {
            return {blocks: shift(blocks, index, -1), cursor: stay};
        }
        if (kind !== "text") return turnInto(blocks, index, "text", 0);
    }

    const id = nextId(blocks);

    if (offset === 0 && text !== "") {
        const above: Block = {...START, depth, id, kind: nextItem(kind)};

        return {blocks: blocks.toSpliced(index, 0, above), cursor: stay};
    }

    const isAtEnd = offset === text.length;
    let place = index + 1;
    let below: Pick<Block, "depth" | "kind"> = {
        depth,
        kind: isAtEnd || isList(kind) ? nextItem(kind) : kind,
    };

    if (isClosed(blocks, index)) {
        place = subtreeEnd(blocks, index);
    } else if (kind === "toggle" || kind === "callout") {
        below = {depth: depth + 1, kind: "text"};
    } else if (isAtEnd && hasChildren(blocks, index)) {
        below = {depth: depth + 1, kind: nextItem(at(blocks, index + 1).kind)};
    }

    return {
        blocks: replace(blocks, index, {text: text.slice(0, offset)}).toSpliced(place, 0, {
            ...START,
            ...below,
            id,
            text: text.slice(offset),
        }),
        cursor: {id, offset: 0},
    };
}

/** What Backspace does at the start of a block. */
export function deleteAtStart(blocks: Blocks, index: number): Edit {
    const block = at(blocks, index);
    const cursor = {id: block.id, offset: 0};

    if (block.kind !== "text") return turnInto(blocks, index, "text", 0);
    if (block.depth > 0 && nextSibling(blocks, index) === -1) {
        return {blocks: shift(blocks, index, -1), cursor};
    }
    const above = shownBlocks(blocks).findLast((other) => other < index);

    if (above === undefined) return {blocks, cursor};
    const before = at(blocks, above);

    if (before.kind === "divider") return {blocks: blocks.toSpliced(above, 1), cursor};

    return {
        blocks: repair(
            replace(blocks, above, {text: before.text + block.text}).toSpliced(index, 1),
        ),
        cursor: {id: before.id, offset: before.text.length},
    };
}

/** Moves a block into the one above it. */
export function indent(blocks: Blocks, index: number): Blocks {
    const above = previousSibling(blocks, index);

    return above === -1 || at(blocks, above).kind === "divider"
        ? blocks
        : shift(replace(blocks, above, {open: true}), index, 1);
}

/** Moves a block out of the one it is in. */
export function outdent(blocks: Blocks, index: number): Blocks {
    return at(blocks, index).depth === 0 ? blocks : shift(blocks, index, -1);
}

/** Puts the blocks from `start` to `end` before `gap`. */
function moveWhole(blocks: Blocks, start: number, end: number, gap: number): Blocks {
    const whole = blocks.slice(start, end);
    const rest = blocks.toSpliced(start, whole.length);

    return rest.toSpliced(gap > start ? gap - whole.length : gap, 0, ...whole);
}

/**
 * Moves a block past the one above or below, or out of the block it is in when it
 * is already first or last.
 */
export function moveByOne(blocks: Blocks, index: number, direction: "up" | "down"): Blocks {
    const {depth} = at(blocks, index);
    const sibling =
        direction === "down" ? nextSibling(blocks, index) : previousSibling(blocks, index);
    const target =
        sibling === -1
            ? blocks.findLastIndex((block, other) => other < index && block.depth < depth)
            : sibling;

    if (target === -1) return blocks;
    const gap = direction === "down" ? subtreeEnd(blocks, target) : target;
    const end = subtreeEnd(blocks, index);
    const out = depth - at(blocks, target).depth;
    const shifted = blocks.map((block, other) =>
        other >= index && other < end ? {...block, depth: block.depth - out} : block,
    );

    return moveWhole(shifted, index, end, gap);
}

/** Copies a block and everything inside it to just below it. */
export function duplicate(blocks: Blocks, index: number, offset: number): Edit {
    const end = subtreeEnd(blocks, index);
    const id = nextId(blocks);
    const copies = blocks.slice(index, end).map((block, count) => ({...block, id: id + count}));

    return {blocks: blocks.toSpliced(end, 0, ...copies), cursor: {id, offset}};
}

/** Opens or closes a toggle. */
export function setOpen(blocks: Blocks, index: number, open: boolean): Blocks {
    return at(blocks, index).kind === "toggle" ? replace(blocks, index, {open}) : blocks;
}

/** Ticks or unticks a to-do. With `sort`, ticked ones go below the others. */
export function setChecked(blocks: Blocks, index: number, checked: boolean, sort: boolean): Blocks {
    const block = at(blocks, index);

    if (block.kind !== "todo" || block.checked === checked) return blocks;
    const changed = replace(blocks, index, {checked});

    if (!sort) return changed;
    const isToDo = (other: number) => other !== -1 && at(changed, other).kind === "todo";
    let first = index;

    for (let other = index; isToDo(other); other = previousSibling(changed, other)) first = other;
    // It goes after the last open to-do in this list, whichever way it changed.
    let target = first;

    for (let other = first; isToDo(other); other = nextSibling(changed, other)) {
        if (other !== index && !at(changed, other).checked) target = subtreeEnd(changed, other);
    }

    return moveWhole(changed, index, subtreeEnd(changed, index), target);
}

/** How the number of an item is written. The style changes with each level. */
export function numberLabel(number: number, level: number): string {
    if (level % 3 === 0) return `${number}.`;

    return level % 3 === 1 ? `${letters(number)}.` : `${roman(number)}.`;
}

/** a to z, then aa, ab and so on. */
function letters(number: number): string {
    let text = "";

    for (let left = number; left > 0; left = Math.floor((left - 1) / 26)) {
        text = String.fromCharCode(97 + ((left - 1) % 26)) + text;
    }

    return text;
}

const ROMAN: [number, string][] = [
    [10, "x"],
    [9, "ix"],
    [5, "v"],
    [4, "iv"],
    [1, "i"],
];

/** For lists in examples, which are short. */
function roman(number: number): string {
    let left = number;
    let text = "";

    for (const [value, sign] of ROMAN) {
        for (; left >= value; left -= value) text += sign;
    }

    return text;
}
