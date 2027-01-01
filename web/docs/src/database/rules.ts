/** How rows are filtered, sorted, grouped and counted, by the rules of `crates/tars_data`. */

import type {Dates, Option, Property, PropertyType, Row, Rows, Value} from "./model";

import {daysBetween, showDay} from "./dates";
import {cleaned, isDates, isList, optionsOf, showNumber, showValue} from "./model";

// Filters

const TEXT = [
    "contains",
    "does not contain",
    "is",
    "is not",
    "starts with",
    "ends with",
    "is empty",
    "is not empty",
] as const;
const NUMBER = ["=", "≠", ">", "<", "≥", "≤", "is empty", "is not empty"] as const;
const CHOICE = ["is", "is not", "is empty", "is not empty"] as const;
const CHOICES = ["contains", "does not contain", "is empty", "is not empty"] as const;
const DATE = [
    "is",
    "is before",
    "is after",
    "is on or before",
    "is on or after",
    "is empty",
    "is not empty",
] as const;

export type Operator =
    | (typeof CHOICE)[number]
    | (typeof CHOICES)[number]
    | (typeof DATE)[number]
    | (typeof NUMBER)[number]
    | (typeof TEXT)[number];

const FILLED = ["is empty", "is not empty"] as const;

const OPERATORS: Record<PropertyType, readonly [Operator, ...Operator[]]> = {
    // A button has nothing to compare, and the app does not offer it.
    button: FILLED,
    checkbox: ["is"],
    date: DATE,
    email: TEXT,
    formula: FILLED,
    "multi-select": CHOICES,
    number: NUMBER,
    relation: CHOICES,
    rollup: FILLED,
    select: CHOICE,
    status: CHOICE,
    text: TEXT,
    title: TEXT,
    url: TEXT,
};

export const operatorsOf = (property: Property): readonly Operator[] => OPERATORS[property.type];

export interface Filter {
    readonly operator: Operator;
    readonly property: string;
    /** As it was typed or picked. */
    readonly value: string;
}

/** What a filter starts with when its property was picked. */
export const newFilter = (property: Property): Filter => ({
    operator: OPERATORS[property.type][0],
    property: property.id,
    value: property.type === "checkbox" ? "Checked" : "",
});

export const needsValue = (operator: Operator) =>
    operator !== "is empty" && operator !== "is not empty";

/** Whether the filter does something. Without a value it does not. */
export const isReady = ({operator, value}: Filter): boolean =>
    !needsValue(operator) || value.trim() !== "";

function fitsText(text: string, operator: Operator, wanted: string): boolean {
    switch (operator) {
        case "contains":
            return text.includes(wanted);
        case "does not contain":
            return !text.includes(wanted);
        case "is not":
            return text !== wanted;
        case "starts with":
            return text.startsWith(wanted);
        case "ends with":
            return text.endsWith(wanted);
        default:
            return text === wanted;
    }
}

function fitsOrder(order: number, operator: Operator): boolean {
    switch (operator) {
        case "≠":
            return order !== 0;
        case ">":
        case "is after":
            return order > 0;
        case "<":
        case "is before":
            return order < 0;
        case "≥":
        case "is on or after":
            return order >= 0;
        case "≤":
        case "is on or before":
            return order <= 0;
        default:
            return order === 0;
    }
}

export function fits(row: Row, property: Property, filter: Filter): boolean {
    const value = row.cells[property.id];
    const {operator, value: wanted} = filter;

    if (!isReady(filter)) return true;
    if (operator === "is empty") return value === undefined;
    if (operator === "is not empty") return value !== undefined;

    switch (property.type) {
        case "checkbox":
            return (value !== undefined) === (wanted === "Checked");
        case "number":
            if (typeof value !== "number") return operator === "≠";

            return fitsOrder(Math.sign(value - Number(wanted)), operator);
        case "date":
            if (!isDates(value)) return false;

            return fitsOrder(value.start.localeCompare(wanted), operator);
        case "multi-select":
        case "relation":
        case "select":
        case "status": {
            const hasIt = isList(value) ? value.includes(wanted) : value === wanted;

            return hasIt === (operator === "is" || operator === "contains");
        }
        case "email":
        case "text":
        case "title":
        case "url":
            return fitsText(
                showValue(property, value).toLowerCase(),
                operator,
                wanted.trim().toLowerCase(),
            );
        case "button":
        case "formula":
        case "rollup":
            return true;
    }
}

/** The value a new row needs so that the filter lets it through. */
export function valueForNewRow(property: Property, filter: Filter): Value | undefined {
    const {operator, value} = filter;

    if (!isReady(filter) || (operator !== "is" && operator !== "contains" && operator !== "=")) {
        return undefined;
    }
    switch (property.type) {
        case "checkbox":
            return value === "Checked" ? true : undefined;
        case "number":
            return Number(value);
        case "date":
            return {start: value};
        case "multi-select":
        case "relation":
            return [value];
        case "select":
        case "status":
            return value;
        case "email":
        case "text":
        case "title":
        case "url":
            return operator === "is" ? value : undefined;
        case "button":
        case "formula":
        case "rollup":
            return undefined;
    }
}

// Sorting

export interface Sort {
    readonly descending: boolean;
    readonly property: string;
}

function compare(property: Property, a: Value, b: Value): number {
    if (typeof a === "number" && typeof b === "number") return a - b;
    if (isDates(a) && isDates(b)) return a.start.localeCompare(b.start);
    const options = optionsOf(property);

    if (options.length > 0) {
        // Options are in the order they have in the property.
        const place = (value: Value) =>
            options.findIndex(({name}) => name === (isList(value) ? value[0] : value));

        return place(a) - place(b);
    }

    return showValue(property, a).localeCompare(showValue(property, b), "en", {
        sensitivity: "base",
    });
}

/** Sorts by the first sort, and by the next one where that is the same. */
export function sortRows(rows: Rows, properties: readonly Property[], sorts: readonly Sort[]) {
    return rows.toSorted((first, second) => {
        for (const {descending, property: id} of sorts) {
            const property = properties.find((property) => property.id === id);
            const [a, b] = [first.cells[id], second.cells[id]];

            if (!property || (a === undefined && b === undefined)) continue;
            // Empty cells are last in both directions.
            if (a === undefined) return 1;
            if (b === undefined) return -1;
            const order = compare(property, a, b);

            if (order !== 0) return descending ? -order : order;
        }

        return 0;
    });
}

// Groups

export interface Group {
    /** The value its rows share. Empty for rows without one. */
    readonly key: string;
    readonly name: string;
    readonly option?: Option;
    readonly rows: Rows;
}

/** Groups of rows that share a value. A row with two options is in two groups. */
export function groupRows(rows: Rows, property: Property): Group[] {
    const none: Group = {key: "", name: `No ${property.name}`, rows: []};
    const options = optionsOf(property);
    const groups: Group[] =
        property.type === "checkbox"
            ? [
                  {key: "", name: "Unchecked", rows: []},
                  {key: "Checked", name: "Checked", rows: []},
              ]
            : [
                  none,
                  ...options.map((option) => ({
                      key: option.name,
                      name: option.name,
                      option,
                      rows: [],
                  })),
              ];
    const keysOf = ({cells}: Row) => {
        const value = cells[property.id];

        if (value === undefined) return [""];
        if (isList(value)) return value;

        return [isDates(value) ? value.start : showValue(property, value)];
    };

    if (options.length === 0 && property.type !== "checkbox") {
        const keys = new Set(
            sortRows(rows, [property], [{descending: false, property: property.id}]).flatMap(
                keysOf,
            ),
        );

        keys.delete("");
        for (const key of keys) {
            groups.push({
                key,
                name: property.type === "date" ? showDay(key) : key,
                rows: [],
            });
        }
    }

    return groups.map((group) => ({
        ...group,
        rows: rows.filter((row) => keysOf(row).includes(group.key)),
    }));
}

/** The value that puts a row in a group, when it comes from the group `from`. */
export function valueInGroup(
    property: Property,
    key: string,
    old?: Value,
    from?: string,
): Value | undefined {
    if (property.type === "multi-select" || property.type === "relation") {
        const kept = (isList(old) ? old : []).filter((name) => name !== from && name !== key);

        return key === "" ? undefined : [...kept, key];
    }
    if (property.type === "checkbox") return cleaned(key === "Checked");
    if (property.type === "date") return key === "" ? undefined : {start: key};

    return cleaned(key);
}

// Totals

const COUNTS = [
    "Count all",
    "Count values",
    "Count unique values",
    "Count empty",
    "Count not empty",
    "Percent empty",
    "Percent not empty",
] as const;
const CHECKED = [
    "Count all",
    "Checked",
    "Unchecked",
    "Percent checked",
    "Percent unchecked",
] as const;
const NUMBERS = ["Sum", "Average", "Median", "Min", "Max", "Range"] as const;
const DATES = ["Earliest date", "Latest date", "Date range"] as const;

export type Total =
    | (typeof CHECKED)[number]
    | (typeof COUNTS)[number]
    | (typeof DATES)[number]
    | (typeof NUMBERS)[number];

export function totalsOf(property: Property): readonly Total[] {
    switch (property.type) {
        case "checkbox":
            return CHECKED;
        case "formula":
        case "number":
        case "rollup":
            return [...COUNTS, ...NUMBERS];
        case "date":
            return [...COUNTS, ...DATES];
        case "button":
        case "email":
        case "multi-select":
        case "relation":
        case "select":
        case "status":
        case "text":
        case "title":
        case "url":
            return COUNTS;
    }
}

const SHORT: Partial<Record<Total, string>> = {
    "Count all": "Count",
    "Count empty": "Empty",
    "Count not empty": "Not empty",
    "Count unique values": "Unique",
    "Count values": "Values",
    "Earliest date": "Earliest",
    "Latest date": "Latest",
    "Percent checked": "Checked",
    "Percent empty": "Empty",
    "Percent not empty": "Not empty",
    "Percent unchecked": "Unchecked",
};

/** The word in front of the result. */
export const shortName = (total: Total): string => SHORT[total] ?? total;

function ofNumbers(total: Total, numbers: readonly number[]): number {
    const sorted = numbers.toSorted((a, b) => a - b);
    const sum = numbers.reduce((sum, number) => sum + number, 0);
    const first = sorted[0] ?? 0;
    const last = sorted.at(-1) ?? 0;
    const middle = sorted[Math.floor(sorted.length / 2)] ?? 0;

    switch (total) {
        case "Average":
            return sum / numbers.length;
        case "Median":
            return sorted.length % 2 === 1
                ? middle
                : ((sorted[sorted.length / 2 - 1] ?? 0) + middle) / 2;
        case "Min":
            return first;
        case "Max":
            return last;
        case "Range":
            return last - first;
        default:
            return sum;
    }
}

function ofDates(total: Total, dates: readonly Dates[]): string {
    const first = dates.map(({start}) => start).sort()[0];
    const last = dates
        .map(({end, start}) => end ?? start)
        .sort()
        .at(-1);

    if (first === undefined || last === undefined) return "";
    if (total === "Earliest date") return showDay(first);
    if (total === "Latest date") return showDay(last);
    const days = daysBetween(first, last);

    return `${days} day${days === 1 ? "" : "s"}`;
}

/** The total of a column as text, which is empty if there is nothing to work with. */
export function totalOf(total: Total, property: Property, rows: Rows): string {
    const values = rows.flatMap(({cells}) => cells[property.id] ?? []) as Value[];
    const cells = rows.map(({cells}) => cells[property.id]).filter((value) => value !== undefined);
    const filled = cells.length;
    const percent = (part: number) =>
        `${rows.length === 0 ? 0 : Math.round((part / rows.length) * 1000) / 10}%`;

    switch (total) {
        case "Count all":
            return String(rows.length);
        case "Count values":
            return String(values.length);
        case "Count unique values":
            return String(new Set(values.map((value) => showValue(property, value))).size);
        case "Count empty":
        case "Unchecked":
            return String(rows.length - filled);
        case "Count not empty":
        case "Checked":
            return String(filled);
        case "Percent empty":
        case "Percent unchecked":
            return percent(rows.length - filled);
        case "Percent not empty":
        case "Percent checked":
            return percent(filled);
        case "Sum":
        case "Average":
        case "Median":
        case "Min":
        case "Max":
        case "Range": {
            const numbers = cells.filter((value) => typeof value === "number");

            return numbers.length === 0
                ? ""
                : showNumber(
                      ofNumbers(total, numbers),
                      "unit" in property ? property.unit : undefined,
                  );
        }
        case "Earliest date":
        case "Latest date":
        case "Date range":
            return ofDates(total, cells.filter(isDates));
    }
}
