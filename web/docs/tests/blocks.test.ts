import type {Blocks, Kind} from "@/editor/blocks";

import {describe, expect, test} from "bun:test";

import {
    applyShortcut,
    deleteAtStart,
    duplicate,
    findShortcut,
    indent,
    insertNew,
    makeBlocks,
    moveByOne,
    numberLabel,
    numberOf,
    outdent,
    setChecked,
    setOpen,
    shownBlocks,
    split,
    turnInto,
} from "@/editor/blocks";

const SIGNS: [string, Kind][] = [
    ["- ", "bullet"],
    ["1. ", "number"],
    ["[ ] ", "todo"],
    ["[x] ", "todo"],
    ["> ", "toggle"],
    ['" ', "quote"],
    ["# ", "h1"],
    ["! ", "callout"],
];

/** Blocks from lines such as `    [ ] text`. */
function page(...lines: string[]): Blocks {
    return makeBlocks(
        ...lines.map((line) => {
            const text = line.trimStart();
            const depth = (line.length - text.length) / 4;

            if (text === "---") return {depth, kind: "divider" as const};
            const [sign, kind] = SIGNS.find(([sign]) => text.startsWith(sign)) ?? [
                "",
                "text" as const,
            ];

            return {checked: sign === "[x] ", depth, kind, text: text.slice(sign.length)};
        }),
    );
}

function lines(blocks: Blocks): string[] {
    return blocks.map(({checked, depth, kind, text}) => {
        const sign = kind === "todo" ? (checked ? "[x] " : "[ ] ") : "";
        const other = SIGNS.find(([, other]) => other === kind)?.[0] ?? "";

        return "    ".repeat(depth) + (kind === "divider" ? "---" : (sign || other) + text);
    });
}

/** Types into the only block and applies what it turns into. */
function typed(text: string, offset = text.length) {
    const blocks = makeBlocks({text});
    const [block] = blocks;
    const kind = block && findShortcut(block, offset);

    return kind ? lines(applyShortcut(blocks, 0, offset, kind).blocks) : null;
}

describe("typing", () => {
    test("turns signs into blocks", () => {
        expect(typed("[]")).toEqual(["[ ] "]);
        expect(typed("- ")).toEqual(["- "]);
        expect(typed("a. ")).toEqual(["1. "]);
        expect(typed("> ")).toEqual(["> "]);
        expect(typed("# Title", 2)).toEqual(["# Title"]);
        expect(typed("---")).toEqual(["---", ""]);
        expect(typed("--- more", 3)).toBeNull();
        expect(typed("x[]")).toBeNull();
    });

    test("leaves headings and callouts alone", () => {
        for (const kind of ["h1", "callout"] as const) {
            const [block] = makeBlocks({kind, text: "[]"});

            expect(block && findShortcut(block, 2)).toBeNull();
        }
    });

    test("the / menu adds below text, and replaces an empty block", () => {
        const below = insertNew(page("Hello /todo"), 0, {end: 11, start: 6}, "todo");

        expect(lines(below.blocks)).toEqual(["Hello ", "[ ] "]);
        expect(lines(insertNew(page("/todo"), 0, {end: 5, start: 0}, "todo").blocks)).toEqual([
            "[ ] ",
        ]);
    });
});

describe("Enter", () => {
    const enter = (index: number, offset: number, ...blocks: string[]) =>
        lines(split(page(...blocks), index, offset).blocks);

    test("goes on with a list", () => {
        expect(enter(0, 2, "- ab")).toEqual(["- ab", "- "]);
        expect(enter(0, 1, "[x] ab")).toEqual(["[x] a", "[ ] b"]);
        expect(enter(0, 2, "# ab")).toEqual(["# ab", ""]);
    });

    test("ends a list one level at a time", () => {
        expect(enter(1, 0, "- a", "    - ")).toEqual(["- a", "- "]);
        expect(enter(0, 0, "- ")).toEqual([""]);
    });

    test("writes inside toggles and callouts", () => {
        expect(enter(0, 1, "> a")).toEqual(["> a", "    "]);
        expect(enter(0, 1, "! a")).toEqual(["! a", "    "]);
        expect(lines(split(setOpen(page("> a", "    b"), 0, false), 0, 1).blocks)).toEqual([
            "> a",
            "    b",
            "> ",
        ]);
    });

    test("goes inside a block that holds others", () => {
        expect(enter(0, 1, "- a", "    [x] b")).toEqual(["- a", "    [ ] ", "    [x] b"]);
    });

    test("at the start adds a line above, and the text keeps its block", () => {
        const {blocks, cursor} = split(page("- a"), 0, 0);

        expect(lines(blocks)).toEqual(["- ", "- a"]);
        expect(blocks[1]?.id).toBe(1);
        expect(cursor).toEqual({id: 1, offset: 0});
    });
});

test("Backspace at the start makes text, then joins it with the text above", () => {
    const first = deleteAtStart(page("- a", "- b"), 1).blocks;

    expect(lines(first)).toEqual(["- a", "b"]);
    expect(lines(deleteAtStart(first, 1).blocks)).toEqual(["- ab"]);
    expect(lines(deleteAtStart(page("---", "a"), 1).blocks)).toEqual(["a"]);
});

test("blocks nest in the one above them", () => {
    const blocks = page("- a", "- b", "    - c");
    const nested = indent(blocks, 1);

    expect(lines(nested)).toEqual(["- a", "    - b", "        - c"]);
    expect(lines(outdent(nested, 1))).toEqual(lines(blocks));
    expect(indent(blocks, 0)).toBe(blocks);
});

test("closed toggles hide what is in them, and open when something moves in", () => {
    const closed = setOpen(page("> a", "    b", "c"), 0, false);

    expect(shownBlocks(closed)).toEqual([0, 2]);
    expect(shownBlocks(indent(closed, 2))).toEqual([0, 1, 2]);
});

test("blocks move with everything inside them", () => {
    const down = moveByOne(page("- a", "    - b", "- c", "- d", "    - e"), 0, "down");

    expect(lines(down)).toEqual(["- c", "- a", "    - b", "- d", "    - e"]);
    // The first or last one inside a block moves out of it.
    expect(lines(moveByOne(down, 2, "up"))).toEqual(["- c", "- b", "- a", "- d", "    - e"]);
    expect(lines(moveByOne(down, 2, "down"))).toEqual(["- c", "- a", "- b", "- d", "    - e"]);
    expect(moveByOne(down, 0, "up")).toBe(down);
});

test("copies have IDs of their own", () => {
    const {blocks} = duplicate(page("- a", "    - b"), 0, 0);

    expect(lines(blocks)).toEqual(["- a", "    - b", "- a", "    - b"]);
    expect(new Set(blocks.map(({id}) => id)).size).toBe(4);
});

test("turning a to-do into a to-do keeps its tick", () => {
    const blocks = page("[x] a");

    expect(turnInto(blocks, 0, "todo", 1).blocks).toBe(blocks);
    expect(lines(turnInto(blocks, 0, "text", 1).blocks)).toEqual(["a"]);
});

test("ticked to-dos can go below the others", () => {
    const blocks = page("[ ] a", "    - b", "[ ] c", "[x] d");
    const ticked = setChecked(blocks, 0, true, true);

    expect(lines(ticked)).toEqual(["[ ] c", "[x] a", "    - b", "[x] d"]);
    expect(lines(setChecked(blocks, 0, true, false))[0]).toBe("[x] a");
});

test("numbers follow their place and level", () => {
    const blocks = page("1. a", "    1. b", "1. c", "text", "1. d");

    expect([0, 1, 2, 4].map((index) => numberOf(blocks, index))).toEqual([1, 1, 2, 1]);
    expect([numberLabel(3, 0), numberLabel(28, 1), numberLabel(14, 2)]).toEqual([
        "3.",
        "ab.",
        "xiv.",
    ]);
});
