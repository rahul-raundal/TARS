"use client";

import type {Block, Blocks, Cursor, Edit} from "./blocks";

import {useState} from "react";

import {applyShortcut, findShortcut} from "./blocks";

interface Page {
    readonly blocks: Blocks;
    /** The block that was typed in. Typing on in it is undone together. */
    readonly typedIn?: number;
}

interface History {
    readonly pages: readonly Page[];
    readonly now: number;
}

/** Blocks that can be edited and undone. */
export function useEditor(start: Blocks, focus: (cursor: Cursor) => void) {
    const [{now, pages}, setHistory] = useState<History>({now: 0, pages: [{blocks: start}]});
    const blocks = pages[now]?.blocks ?? start;

    /** Adds pages after this one, or after the one before if this one is `replaced`. */
    const push = (added: readonly Page[], replaced = false) => {
        setHistory((history) => {
            const kept = history.pages.slice(0, history.now + (replaced ? 0 : 1));

            return {now: kept.length + added.length - 1, pages: [...kept, ...added]};
        });
    };

    const edit = (next: Edit) => {
        if (next.blocks === blocks) return;
        focus(next.cursor);
        push([{blocks: next.blocks}]);
    };

    const type = (block: Block, text: string, offset: number) => {
        const index = blocks.indexOf(block);
        const typed = blocks.map((other) => (other === block ? {...block, text} : other));
        const page = {blocks: typed, typedIn: block.id};
        const kind =
            text.length > block.text.length ? findShortcut({...block, text}, offset) : null;

        const goesOn = pages[now]?.typedIn === block.id;

        if (kind) {
            // Two steps, so that undo brings back what was typed.
            const made = applyShortcut(typed, index, offset, kind);

            focus(made.cursor);
            push([page, {blocks: made.blocks}], goesOn);
        } else {
            push([page], goesOn);
        }
    };

    /** Goes back (-1) or forward (1), and stays in the block `id` if it is there. */
    const go = (by: -1 | 1, id: number) => {
        const to = pages[now + by];

        if (!to) return;
        const block = to.blocks.find((other) => other.id === id) ?? to.blocks.find(isText);

        if (block) focus({id: block.id, offset: block.text.length});
        setHistory({now: now + by, pages});
    };

    return {blocks, edit, go, type};
}

const isText = ({kind}: Block) => kind !== "divider";
