"use client";

import type {Block, Blocks, Cursor, Kind} from "./blocks";
import type {KeyboardEvent} from "react";

import {useId, useLayoutEffect, useRef, useState} from "react";

import {BlockRow} from "./block-row";
import {
    deleteAtStart,
    duplicate,
    indent,
    insertNew,
    moveByOne,
    outdent,
    setChecked,
    setOpen,
    shownBlocks,
    split,
    turnInto,
} from "./blocks";
import {findQuery, kindOfKeys, searchMenu} from "./menu";
import {useEditor} from "./use-editor";

const NAMES: Record<Kind, string> = {
    bullet: "Bulleted list",
    callout: "Callout",
    divider: "Divider",
    h1: "Heading 1",
    h2: "Heading 2",
    h3: "Heading 3",
    number: "Numbered list",
    quote: "Quote",
    text: "Text",
    todo: "To-do",
    toggle: "Toggle",
};

interface EditorProps {
    /** What the example shows, for screen readers. */
    label: string;
    /** In empty lines of text. */
    placeholder?: string;
    /** Whether ticked to-dos move below the others. */
    sort?: boolean;
    start: Blocks;
}

interface OpenMenu extends Cursor {
    picked: number;
}

/** The held keys and the key, such as `Ctrl+Shift+4`. */
function keysOf({code, ctrlKey, key, shiftKey}: KeyboardEvent): string {
    const name = code.startsWith("Digit") && ctrlKey ? code.slice(5) : key;

    return `${ctrlKey ? "Ctrl+" : ""}${shiftKey ? "Shift+" : ""}${name}`;
}

/** Scrolls only the menu. `scrollIntoView` would move the page and the example as well. */
function showInMenu(row: HTMLElement | null) {
    const menu = row?.parentElement;

    if (!row || !menu) return;
    const above = row.offsetTop - menu.scrollTop;
    const below = above + row.offsetHeight - menu.clientHeight;

    if (above < 0) menu.scrollTop += above;
    else if (below > 0) menu.scrollTop += below;
}

/** A few blocks that can be edited with the keys of Tars. */
export function Editor({label, placeholder = "", sort = false, start}: EditorProps) {
    const list = useRef<HTMLUListElement>(null);
    const wanted = useRef<Cursor | null>(null);
    // After Escape, Tab leaves the example. Otherwise nobody could get out with keys.
    const isLeaving = useRef(false);
    const [menu, setMenu] = useState<OpenMenu | null>(null);
    const menuId = useId();
    const {blocks, edit, go, type} = useEditor(start, (cursor) => {
        wanted.current = cursor;
    });

    const fieldOf = (id: number) =>
        list.current?.querySelector<HTMLTextAreaElement>(`[data-block="${id}"] textarea`);

    useLayoutEffect(() => {
        const cursor = wanted.current;

        if (!cursor) return;
        wanted.current = null;
        const field = list.current?.querySelector<HTMLTextAreaElement>(
            `[data-block="${cursor.id}"] textarea`,
        );

        field?.focus({preventScroll: true});
        field?.setSelectionRange(cursor.offset, cursor.offset);
    });

    const menuOf = (block: Block) => {
        if (menu?.id !== block.id) return null;
        const typed = findQuery(block.text, menu.offset);
        const items = typed ? searchMenu(typed.query) : [];

        return typed && items.length > 0
            ? {items, picked: Math.min(menu.picked, items.length - 1), typed}
            : null;
    };

    const pick = (block: Block, kind: Kind) => {
        const open = menuOf(block);

        setMenu(null);
        if (open) edit(insertNew(blocks, blocks.indexOf(block), open.typed, kind));
    };

    /** What a key does, or nothing if the browser should do what it does. */
    const commandOf = (event: KeyboardEvent<HTMLTextAreaElement>, block: Block) => {
        const keys = keysOf(event);
        const {selectionEnd, selectionStart: offset} = event.currentTarget;
        const isCursor = offset === selectionEnd;
        const index = blocks.indexOf(block);
        const cursor = {id: block.id, offset};
        const open = menuOf(block);
        const canTab = isLeaving.current;

        isLeaving.current = keys === "Escape" || (canTab && keys === "Shift+Shift");

        if (open) {
            const count = open.items.length;
            const item = open.items[open.picked];
            const step = (by: number) => () =>
                setMenu({...cursor, picked: (open.picked + by + count) % count});

            if (keys === "ArrowDown") return step(1);
            if (keys === "ArrowUp") return step(-1);
            if (item && (keys === "Enter" || keys === "Tab")) return () => pick(block, item.kind);
            if (keys === "Escape") {
                isLeaving.current = false;

                return () => setMenu(null);
            }
        }

        const kind = kindOfKeys(keys);

        if (kind) return () => edit(turnInto(blocks, index, kind, offset));

        const step = (by: -1 | 1) => {
            const shown = shownBlocks(blocks).filter((other) => blocks[other]?.kind !== "divider");
            const next = blocks[shown[shown.indexOf(index) + by] ?? -1];

            return next && (() => fieldOf(next.id)?.focus());
        };

        switch (keys) {
            case "Enter":
                return isCursor && (() => edit(split(blocks, index, offset)));
            case "Backspace":
                return selectionEnd === 0 && (() => edit(deleteAtStart(blocks, index)));
            case "Tab":
                return !canTab && (() => edit({blocks: indent(blocks, index), cursor}));
            case "Shift+Tab":
                return !canTab && (() => edit({blocks: outdent(blocks, index), cursor}));
            case "Ctrl+Enter":
                return () =>
                    edit({
                        blocks:
                            block.kind === "toggle"
                                ? setOpen(blocks, index, !block.open)
                                : setChecked(blocks, index, !block.checked, sort),
                        cursor,
                    });
            case "Ctrl+Shift+ArrowUp":
                return () => edit({blocks: moveByOne(blocks, index, "up"), cursor});
            case "Ctrl+Shift+ArrowDown":
                return () => edit({blocks: moveByOne(blocks, index, "down"), cursor});
            case "Ctrl+d":
                return () => edit(duplicate(blocks, index, offset));
            case "Ctrl+z":
                return () => go(-1, block.id);
            case "Ctrl+y":
            case "Ctrl+Shift+Z":
                return () => go(1, block.id);
            case "ArrowUp":
                return !block.text.slice(0, offset).includes("\n") && step(-1);
            case "ArrowDown":
                return !block.text.slice(offset).includes("\n") && step(1);
            default:
                return null;
        }
    };

    return (
        <ul ref={list} aria-label={label} className="ed-blocks" role="list">
            {shownBlocks(blocks).map((index) => {
                const block = blocks[index];

                if (!block) return null;
                const open = menuOf(block);

                return (
                    <BlockRow
                        key={block.id}
                        block={block}
                        blocks={blocks}
                        index={index}
                        onCheck={(checked) =>
                            edit({
                                blocks: setChecked(blocks, index, checked, sort),
                                cursor: {id: block.id, offset: block.text.length},
                            })
                        }
                        onFold={(isOpen) =>
                            edit({
                                blocks: setOpen(blocks, index, isOpen),
                                cursor: {id: block.id, offset: block.text.length},
                            })
                        }
                    >
                        <span className="ed-text" data-text={block.text}>
                            <textarea
                                aria-activedescendant={
                                    open ? `${menuId}-${open.picked}` : undefined
                                }
                                aria-controls={open ? menuId : undefined}
                                aria-label={NAMES[block.kind]}
                                autoComplete="off"
                                placeholder={
                                    block.kind === "text" ? placeholder : NAMES[block.kind]
                                }
                                rows={1}
                                spellCheck={false}
                                value={block.text}
                                onBlur={() => setMenu(null)}
                                onChange={({target}) => {
                                    const offset = target.selectionStart;

                                    setMenu(
                                        findQuery(target.value, offset)
                                            ? {id: block.id, offset, picked: 0}
                                            : null,
                                    );
                                    type(block, target.value, offset);
                                }}
                                onKeyDown={(event) => {
                                    // Enter may belong to a menu with Hindi or Japanese words.
                                    if (
                                        event.nativeEvent.isComposing ||
                                        event.altKey ||
                                        event.metaKey
                                    )
                                        return;
                                    const command = commandOf(event, block);

                                    if (!command) return;
                                    event.preventDefault();
                                    command();
                                }}
                            />
                        </span>
                        {open ? (
                            <ul aria-label="Blocks" className="ed-menu" id={menuId} role="listbox">
                                {open.items.map((item, at) => (
                                    <li
                                        key={item.kind}
                                        ref={at === open.picked ? showInMenu : undefined}
                                        aria-selected={at === open.picked}
                                        id={`${menuId}-${at}`}
                                        role="option"
                                        // Before the text loses the focus, which would close the menu.
                                        onMouseDown={(event) => {
                                            event.preventDefault();
                                            pick(block, item.kind);
                                        }}
                                    >
                                        <span
                                            aria-hidden
                                            className="w-6 text-center text-(--tars-faint)"
                                        >
                                            {item.symbol}
                                        </span>
                                        <span className="flex-1">{item.label}</span>
                                        <span className="text-xs text-(--tars-faint)">
                                            {item.keys}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        ) : null}
                    </BlockRow>
                );
            })}
        </ul>
    );
}
