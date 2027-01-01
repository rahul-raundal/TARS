/*
 * How Tars sorts, groups and filters notes. The rules are those of `note.rs`,
 * `date_group.rs` and `smart.rs` in `crates/tars_core`.
 */

import type {Day} from "@/database/dates";

import type {Folder, Note} from "./sample";

import {addDays, showDay} from "@/database/dates";

// Lists

export const ORDERS = ["Date Edited", "Date Created", "Title"] as const;

export type Order = (typeof ORDERS)[number];

/** The part of a list that a day is in. Later days count as today. */
export function groupOf(day: Day, today: Day): string {
    if (day >= today) return "Today";
    if (day >= addDays(today, -1)) return "Yesterday";
    if (day >= addDays(today, -7)) return "Previous 7 Days";
    if (day >= addDays(today, -30)) return "Previous 30 Days";
    if (day.slice(0, 4) !== today.slice(0, 4)) return day.slice(0, 4);

    return showDay(day, "month").split(" ")[0] ?? "";
}

/** When a note was edited, as its row says it. */
export function showEdited({edited, time}: Note, today: Day): string {
    const group = groupOf(edited, today);

    if (group === "Today") return time;
    if (group === "Yesterday") return group;
    if (group === "Previous 7 Days") return showDay(edited, "longWeekday");
    if (group === edited.slice(0, 4)) return showDay(edited, "medium");

    return showDay(edited, "short");
}

const dayOf = (note: Note, order: Order): Day | undefined =>
    order === "Title" ? undefined : order === "Date Created" ? note.created : note.edited;

/** Pinned notes come first. */
export function sortNotes(notes: readonly Note[], order: Order): Note[] {
    const keyOf = (note: Note) => `${dayOf(note, order) ?? ""} ${note.time}`;
    const sorted = notes.toSorted((a, b) =>
        order === "Title"
            ? a.title.toLowerCase().localeCompare(b.title.toLowerCase(), "en")
            : keyOf(b).localeCompare(keyOf(a), "en"),
    );

    return [
        ...sorted.filter(({isPinned}) => isPinned),
        ...sorted.filter(({isPinned}) => !isPinned),
    ];
}

export interface Group {
    readonly name?: string;
    readonly notes: readonly Note[];
}

interface Listing {
    isByDate: boolean;
    order: Order;
    today: Day;
}

/** The notes of a list in their order, under the headings that it shows. */
export function groupNotes(notes: readonly Note[], {isByDate, order, today}: Listing): Group[] {
    const groups: {name: string | undefined; notes: Note[]}[] = [];
    const hasPinned = notes.some(({isPinned}) => isPinned);

    for (const note of sortNotes(notes, order)) {
        const day = isByDate ? dayOf(note, order) : undefined;
        const name = note.isPinned
            ? "Pinned"
            : day !== undefined
              ? groupOf(day, today)
              : hasPinned
                ? "Notes"
                : undefined;
        const last = groups.at(-1);

        if (last && last.name === name) last.notes.push(note);
        else groups.push({name, notes: [note]});
    }

    return groups.map(({name, notes}) => (name === undefined ? {notes} : {name, notes}));
}

// Folders

/** Whether `folder` is `ancestor`, or anywhere inside it. */
export function isInside(folders: readonly Folder[], folder: string, ancestor: string): boolean {
    let current: string | undefined = folder;

    while (current !== undefined) {
        if (current === ancestor) return true;
        current = folders.find(({id}) => id === current)?.parent;
    }

    return false;
}

// Smart folders

export const MATCHING = ["all", "any"] as const;

export type Matching = (typeof MATCHING)[number];

export const RANGES = [
    "Today",
    "Yesterday",
    "Last 7 days",
    "Last 30 days",
    "Last 3 months",
    "Last 12 months",
] as const;

export type Range = (typeof RANGES)[number];

export const CHECKLISTS = ["Has a checklist", "Has unticked items", "All items ticked"] as const;

export type Rule =
    | {readonly kind: "Tag"; readonly value: string}
    | {readonly kind: "Untagged notes only"}
    | {readonly kind: "Date created" | "Date edited"; readonly value: Range}
    | {readonly kind: "Checklists"; readonly value: (typeof CHECKLISTS)[number]}
    | {readonly kind: "Pinned notes only"};

/** The same day some months earlier, or the last one of a shorter month. */
function monthsBefore(day: Day, count: number): Day {
    const [year = 0, month = 1, date = 1] = day.split("-").map(Number);
    const last = new Date(Date.UTC(year, month - count, 0)).getUTCDate();

    return new Date(Date.UTC(year, month - 1 - count, Math.min(date, last)))
        .toISOString()
        .slice(0, 10);
}

/** The first and last day of a range. Today is one of the last days. */
export function daysOf(range: Range, today: Day): readonly [Day, Day] {
    switch (range) {
        case "Today":
            return [today, today];
        case "Yesterday":
            return [addDays(today, -1), addDays(today, -1)];
        case "Last 7 days":
            return [addDays(today, -6), today];
        case "Last 30 days":
            return [addDays(today, -29), today];
        case "Last 3 months":
            return [monthsBefore(today, 3), today];
        case "Last 12 months":
            return [monthsBefore(today, 12), today];
    }
}

function isIn(range: Range, day: Day, today: Day): boolean {
    const [first, last] = daysOf(range, today);

    return first <= day && day <= last;
}

function fitsRule(rule: Rule, note: Note, today: Day): boolean {
    switch (rule.kind) {
        case "Tag":
            return note.tags.includes(rule.value);
        case "Untagged notes only":
            return note.tags.length === 0;
        case "Date created":
            return isIn(rule.value, note.created, today);
        case "Date edited":
            return isIn(rule.value, note.edited, today);
        case "Checklists":
            if (rule.value === "Has a checklist") return note.checklist !== undefined;

            return note.checklist === (rule.value === "Has unticked items" ? "unticked" : "ticked");
        case "Pinned notes only":
            return note.isPinned === true;
    }
}

/** Without rules, no note fits. */
export function fitsRules(
    rules: readonly Rule[],
    matching: Matching,
    note: Note,
    today: Day,
): boolean {
    if (rules.length === 0) return false;
    const fits = (rule: Rule) => fitsRule(rule, note, today);

    return matching === "all" ? rules.every(fits) : rules.some(fits);
}

// Tags

/** The tags that are picked in the sidebar, and those that are left out. */
export interface TagFilter {
    readonly matching: Matching;
    readonly with: readonly string[];
    readonly without: readonly string[];
}

export const NO_TAGS: TagFilter = {matching: "all", with: [], without: []};

/** Goes round: picked, left out, not picked. */
export function clickTag(filter: TagFilter, tag: string): TagFilter {
    if (filter.with.includes(tag)) {
        return {
            ...filter,
            with: filter.with.filter((other) => other !== tag),
            without: [...filter.without, tag],
        };
    }
    if (filter.without.includes(tag)) {
        return {...filter, without: filter.without.filter((other) => other !== tag)};
    }

    return {...filter, with: [...filter.with, tag]};
}

/** With nothing picked, every note with a tag fits. */
export function fitsTags(filter: TagFilter, tags: readonly string[]): boolean {
    if (tags.length === 0 || filter.without.some((tag) => tags.includes(tag))) return false;
    if (filter.with.length === 0) return true;
    const has = (tag: string) => tags.includes(tag);

    return filter.matching === "all" ? filter.with.every(has) : filter.with.some(has);
}
