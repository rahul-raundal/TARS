"use client";

import type {KeyboardEvent} from "react";

import type {Property, Rows, Value} from "./model";

import {useState} from "react";

import {cleaned, setCell, withOptions} from "./model";

export interface Database {
    readonly properties: readonly Property[];
    readonly rows: Rows;
}

interface History {
    readonly now: number;
    readonly pages: readonly Database[];
}

/** Sets a property of one row or of several. Options that are new are added to the property. */
export type SetCells = (ids: readonly string[], property: string, value: Value | undefined) => void;

/** Whether keys such as Ctrl+Z are for a field and not for the database. */
const isField = (target: EventTarget) =>
    target instanceof HTMLInputElement && target.type !== "checkbox";

/** A database that can be changed and undone. */
export function useDatabase(start: Database) {
    const [{now, pages}, setHistory] = useState<History>({now: 0, pages: [start]});
    const database = pages[now] ?? start;
    const {properties, rows} = database;

    const push = (next: Database) =>
        setHistory({now: now + 1, pages: [...pages.slice(0, now + 1), next]});

    const change = (next: Rows) => {
        if (next !== rows) push({properties, rows: next});
    };

    const set: SetCells = (ids, id, value) => {
        const isSame = rows.every(
            ({cells, id: row}) => !ids.includes(row) || cells[id] === cleaned(value),
        );

        if (isSame) return;
        push({
            properties: properties.map((property) =>
                property.id === id ? withOptions(property, value) : property,
            ),
            rows: rows.map((row) => (ids.includes(row.id) ? setCell(row, id, value) : row)),
        });
    };

    /** For the element around the database. */
    const onKeyDown = (event: KeyboardEvent) => {
        if (!event.ctrlKey || event.altKey || isField(event.target)) return;
        const key = event.key.toLowerCase();
        const by = key === "z" && !event.shiftKey ? -1 : key === "y" || key === "z" ? 1 : 0;

        if (by === 0) return;
        event.preventDefault();
        if (pages[now + by]) setHistory({now: now + by, pages});
    };

    return {change, onKeyDown, properties, rows, set};
}
