import type {Day} from "./dates";

import {showDay} from "./dates";

export type Tint =
    "blue" | "brown" | "green" | "grey" | "orange" | "pink" | "purple" | "red" | "yellow";

export const STATUS_GROUPS = ["To-do", "In progress", "Complete"] as const;

export interface Option {
    readonly name: string;
    readonly tint: Tint;
    /** Only options of a status have one. */
    readonly group?: (typeof STATUS_GROUPS)[number];
}

export type Unit = "€" | "h";

interface Base {
    readonly id: string;
    readonly name: string;
}

export type Property = Base &
    (
        | {readonly type: "button" | "checkbox" | "date" | "email" | "text" | "title" | "url"}
        | {readonly type: "multi-select" | "select" | "status"; readonly options: readonly Option[]}
        | {readonly type: "formula" | "number" | "rollup"; readonly unit?: Unit}
        // The options of a relation are the titles of the rows it can lead to.
        | {readonly type: "relation"; readonly one?: boolean; readonly options: readonly Option[]}
    );

export type PropertyType = Property["type"];

/** Whether Tars fills it in by itself. */
export const isAutomatic = ({type}: Property): boolean => type === "formula" || type === "rollup";

/** A date, or the days from the first to the last. */
export interface Dates {
    readonly end?: Day;
    readonly start: Day;
}

/** Options are known by their name. An empty cell has no value at all. */
export type Value = Dates | boolean | number | string | readonly string[];

/** Every row is a page. Its title is the value of `name`. */
export interface Row {
    readonly cells: Readonly<Record<string, Value | undefined>>;
    readonly id: string;
}

export type Rows = readonly Row[];

export const isDates = (value: Value | undefined): value is Dates =>
    typeof value === "object" && "start" in value;

export const isList = (value: Value | undefined): value is readonly string[] =>
    Array.isArray(value);

/** An unticked box, a text without letters and a list without items are all empty cells. */
export function cleaned(value: Value | undefined): Value | undefined {
    if (value === false || value === "") return undefined;
    if (isList(value) && value.length === 0) return undefined;

    return value;
}

export const titleOf = (row: Row): string => {
    const title = row.cells["name"];

    return typeof title === "string" ? title : "Untitled";
};

export const optionsOf = (property: Property): readonly Option[] =>
    "options" in property ? property.options : [];

export const optionNamed = (property: Property, name: string): Option | undefined =>
    optionsOf(property).find((option) => option.name === name);

const ROUNDED = new Intl.NumberFormat("en-GB", {maximumFractionDigits: 2, useGrouping: false});

export function showNumber(number: number, unit?: Unit): string {
    const text = ROUNDED.format(Math.abs(number));
    const sign = number < 0 ? "-" : "";

    if (unit === "€") return `${sign}€${Number.isInteger(number) ? text : number.toFixed(2)}`;

    return unit ? `${sign}${text} ${unit}` : sign + text;
}

export const showDates = ({end, start}: Dates, pattern: "full" | "short" = "full"): string =>
    end === undefined
        ? showDay(start, pattern)
        : `${showDay(start, pattern)} → ${showDay(end, pattern)}`;

/** A value as plain text. */
export function showValue(property: Property, value: Value | undefined): string {
    if (value === undefined) return "";
    if (typeof value === "boolean") return value ? "Checked" : "Unchecked";
    if (typeof value === "number") {
        return showNumber(value, "unit" in property ? property.unit : undefined);
    }
    if (isDates(value)) return showDates(value);

    return typeof value === "string" ? value : value.join(", ");
}

let count = 0;

/** A new row. Its name only has to differ from those of the other rows on the page. */
export const newRow = (cells: Row["cells"] = {}): Row => ({cells, id: `new-${(count += 1)}`});

export const setCell = (row: Row, property: string, value: Value | undefined): Row => ({
    ...row,
    cells: {...row.cells, [property]: cleaned(value)},
});

/** Puts a row where another one is, from whichever side it comes. */
export function moveRow(rows: Rows, from: string, to: string): Rows {
    const row = rows.find(({id}) => id === from);
    const place = rows.findIndex(({id}) => id === to);

    if (!row || place < 0 || from === to) return rows;
    const others = rows.filter((other) => other !== row);

    return [...others.slice(0, place), row, ...others.slice(place)];
}

const NEW_TINTS: readonly Tint[] = ["pink", "yellow", "red", "green", "grey"];

/** The property with every option that a value has. */
export function withOptions(property: Property, value: Value | undefined): Property {
    if (!("options" in property) || property.type === "relation") return property;
    const names = isList(value) ? value : typeof value === "string" ? [value] : [];
    const added = names.filter((name) => !optionNamed(property, name));

    if (added.length === 0) return property;
    const {options} = property;

    return {
        ...property,
        options: [
            ...options,
            ...added.map((name, index): Option => ({
                name,
                tint: NEW_TINTS[(options.length + index) % NEW_TINTS.length] ?? "grey",
                ...(property.type === "status" && {group: "To-do"}),
            })),
        ],
    };
}
