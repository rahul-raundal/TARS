/*
 * How Tars searches notes. The rules are a part of those in
 * `crates/tars_core/src/search_words.rs` and `crates/tars_store/src/search.rs`.
 */

import type {Day} from "@/database/dates";

import type {Note} from "./sample";

import {addDays, addMonths, weekday} from "@/database/dates";

/** The first and the last day of some time. Either can be open. */
export interface Days {
    readonly first?: Day | undefined;
    readonly last?: Day | undefined;
}

export const HAVING = {
    attachments: "Notes with attachments",
    checklists: "Notes with checklists",
    links: "Notes with links to other notes",
    tags: "Notes with tags",
    unticked: "Notes with unticked to-dos",
} as const;

export type Having = keyof typeof HAVING;

/** A search in everyday words, taken apart. */
export interface SearchWords {
    readonly created?: Days | undefined;
    readonly edited?: Days | undefined;
    readonly having?: Having | undefined;
    /** The words that are left to look for. */
    readonly text: string;
}

const MONTHS = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const WEEKDAYS = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const NUMBERS = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
];
const VERBS: Record<string, "created" | "edited"> = {
    added: "created",
    changed: "edited",
    created: "created",
    edited: "edited",
    made: "created",
    modified: "edited",
    updated: "edited",
    written: "created",
    wrote: "created",
};
/** Words that only introduce the rest of a search. */
const FILLERS = new Set(
    "a all any about find for i me my note notes page pages search show that the was were which with have".split(
        " ",
    ),
);
const LONGEST_DATE = 5;

/** The place of a word in a list, if it has at least three of its letters. */
const indexOf = (names: readonly string[], word = "") =>
    word.length < 3 ? -1 : names.findIndex((name) => name.startsWith(word));

const isDay = (day: Day) => !Number.isNaN(Date.parse(day)) && addDays(day, 0) === day;
const write = (year: number, month: number, day: number): Day =>
    `${year}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;

function wholeMonth(year: number, month: number): Days {
    const first = write(year, month + 1, 1);

    return {first, last: addDays(addMonths(first, 1), -1)};
}

const wholeYear = (year: number): Days => ({first: write(year, 1, 1), last: write(year, 12, 31)});

/** The week, month or year that is `step` away from the one with `today`. */
function unitAround(unit: string, step: number, today: Day): Days | undefined {
    const year = Number(today.slice(0, 4));

    if (unit === "week") {
        const first = addDays(today, step * 7 - weekday(today));

        return {first, last: addDays(first, 6)};
    }
    if (unit === "month") {
        const first = addMonths(today, step);

        return wholeMonth(Number(first.slice(0, 4)), Number(first.slice(5, 7)) - 1);
    }

    return unit === "year" ? wholeYear(year + step) : undefined;
}

function oneDay(words: readonly string[], today: Day): Days | undefined {
    const [first = "", second = "", third] = words;
    const just = (day: Day): Days | undefined => (isDay(day) ? {first: day, last: day} : undefined);

    if (words.length === 1) {
        const step = {today: 0, tomorrow: 1, yesterday: -1}[first];

        if (step !== undefined) return just(addDays(today, step));
        if (/^\d{4}-\d{2}-\d{2}$/.test(first)) return just(first);
    }
    if (words.length === 2 && first === "last") {
        const day = indexOf(WEEKDAYS, second);

        if (day >= 0) return just(addDays(today, -((weekday(today) - day + 6) % 7) - 1));
    }
    const month = indexOf(MONTHS, second);

    if (/^\d{1,2}$/.test(first) && month >= 0 && (third === undefined || /^\d{4}$/.test(third))) {
        return just(write(Number(third ?? today.slice(0, 4)), month + 1, Number(first)));
    }

    return undefined;
}

function period(words: readonly string[], today: Day): Days | undefined {
    if (words[0] === "the") return period(words.slice(1), today);
    const year = Number(today.slice(0, 4));
    const [first = "", second = "", third = ""] = words;
    const month = indexOf(MONTHS, first);
    const isPast = ["last", "past", "previous"].includes(first);

    if (words.length === 2 && first === "this") return unitAround(second, 0, today);
    if (words.length === 2 && isPast && first !== "past") {
        return unitAround(second, -1, today) ?? oneDay(words, today);
    }
    if (words.length === 3 && isPast) {
        const count = NUMBERS.includes(second) ? NUMBERS.indexOf(second) + 1 : Number(second);
        const unit = third.replace(/s$/, "");

        if (!Number.isInteger(count) || count < 1 || count > 999) return undefined;
        // Today is one of the days.
        const back = {
            day: addDays(today, -count),
            month: `${addMonths(today, -count).slice(0, 8)}${today.slice(8)}`,
            week: addDays(today, -7 * count),
            year: `${year - count}${today.slice(4)}`,
        }[unit];

        return back === undefined || !isDay(back)
            ? undefined
            : {first: addDays(back, 1), last: today};
    }
    if (month >= 0) {
        const rest = words.slice(1).join(" ");

        if (/^(?:(?:from|of|in) )?last year$/.test(rest)) return wholeMonth(year - 1, month);
        if (/^(?:(?:from|of|in) )?this year$/.test(rest)) return wholeMonth(year, month);
        if (/^\d{4}$/.test(rest)) return wholeMonth(Number(rest), month);
        // The last one that has begun.
        if (rest === "")
            return wholeMonth(write(year, month + 1, 1) > today ? year - 1 : year, month);
    }
    if (words.length === 1 && /^\d{4}$/.test(first)) return wholeYear(Number(first));

    return oneDay(words, today);
}

function days([first = "", ...rest]: readonly string[], today: Day): Days | undefined {
    const found = () => period(rest, today);

    switch (first) {
        case "before": {
            const day = found()?.first;

            return day === undefined ? undefined : {last: addDays(day, -1)};
        }
        case "after": {
            const day = found()?.last;

            return day === undefined ? undefined : {first: addDays(day, 1)};
        }
        case "since": {
            const day = found()?.first;

            return day === undefined ? undefined : {first: day};
        }
        case "in":
        case "on":
        case "from":
        case "during":
            return found();
        default:
            return period([first, ...rest], today);
    }
}

/** Reads the time at the start of some words, and says how many it took. */
function daysAfter(words: readonly string[], today: Day): {days: Days; used: number} | undefined {
    for (let used = Math.min(words.length, LONGEST_DATE); used > 0; used -= 1) {
        const found = days(words.slice(0, used), today);

        if (found) return {days: found, used};
    }

    return undefined;
}

const TO_DO = /^(?:checklists?|to-?dos?|tasks|items)$/;

/** Finds `with attachments` and the like, and the words that say it. */
function havingIn(words: readonly string[]) {
    const at = words.findIndex((word) => /^(?:with|have|having)$/.test(word));
    const [first = "", second = ""] = at < 0 ? [] : words.slice(at + 1);
    const found = (having: Having, count: number) => ({at, count: count + 1, having});

    if (/^(?:unticked|unfinished|open)$/.test(first) && TO_DO.test(second)) {
        return found("unticked", 2);
    }
    if (TO_DO.test(first)) return found("checklists", 1);
    if (/^links?$/.test(first)) return found("links", 1);
    if (/^tags?$/.test(first)) return found("tags", 1);
    if (/^(?:attachment|file|document|pdf|picture|photo|image)s?$/.test(first)) {
        return found("attachments", 1);
    }

    return undefined;
}

/** Takes a search apart. `undefined` if it only holds words to look for. */
export function readSearch(typed: string, today: Day): SearchWords | undefined {
    let words = typed
        .toLowerCase()
        .split(/\s+/)
        .map((word) => word.replaceAll(/^[,?.!]+|[,?.!]+$/g, ""))
        .filter(Boolean);
    const found: {created?: Days; edited?: Days; having?: Having} = {};

    for (;;) {
        const at = words.findIndex((word) => Object.hasOwn(VERBS, word));
        const verb = VERBS[words[at] ?? ""];
        const time = at < 0 ? undefined : daysAfter(words.slice(at + 1), today);

        if (!verb || !time) break;
        found[verb] = time.days;
        words = words.toSpliced(at, time.used + 1);
    }
    const having = havingIn(words);

    if (having) {
        found.having = having.having;
        words = words.toSpliced(having.at, having.count);
    }
    if (Object.keys(found).length === 0) return undefined;

    return {...found, text: words.filter((word) => !FILLERS.has(word)).join(" ")};
}

// Finding notes

export const SEARCH_ORDERS = ["Best match", "Last edited", "Newest"] as const;

export interface Query {
    readonly created?: Days | undefined;
    readonly edited?: Days | undefined;
    readonly folder?: string | undefined;
    readonly having?: Having | undefined;
    readonly isTitleOnly: boolean;
    readonly order: (typeof SEARCH_ORDERS)[number];
    readonly text: string;
}

export interface Piece {
    readonly isFound: boolean;
    readonly text: string;
}

export interface Hit {
    /** The file that has the words, if the note doesn't. */
    readonly file?: string;
    readonly note: Note;
    readonly pieces: readonly Piece[];
}

/** The words of a search, with what is in quotes as one. */
function termsOf(text: string): string[] {
    return text
        .split('"')
        .flatMap((part, index) => (index % 2 === 1 ? [part.trim()] : part.split(/\s+/)))
        .filter((term) => /[\p{L}\p{N}]/u.test(term));
}

const quote = (term: string) => term.replaceAll(/[.*+?^${}()|[\]\\]/g, String.raw`\$&`);

/** Finds the words where a word of the text starts like them. */
const startOf = (terms: readonly string[]) =>
    new RegExp(`(?<![\\p{L}\\p{N}])(?:${terms.map(quote).join("|")})`, "giu");

/** The text in pieces, with the words that were searched for apart. */
export function markFound(text: string, search: string): Piece[] {
    const terms = termsOf(search);

    if (terms.length === 0) return [{isFound: false, text}];
    const pieces: Piece[] = [];
    let end = 0;

    for (const {0: found, index} of text.matchAll(startOf(terms))) {
        if (index > end) pieces.push({isFound: false, text: text.slice(end, index)});
        pieces.push({isFound: true, text: found});
        end = index + found.length;
    }
    if (end < text.length) pieces.push({isFound: false, text: text.slice(end)});

    return pieces;
}

const isWithin = ({first, last}: Days, day: Day) =>
    (first === undefined || first <= day) && (last === undefined || day <= last);

function has({checklist, files, links, tags}: Note, having: Having): boolean {
    switch (having) {
        case "attachments":
            return files.length > 0;
        case "checklists":
            return checklist !== undefined;
        case "links":
            return links.length > 0;
        case "tags":
            return tags.length > 0;
        case "unticked":
            return checklist === "unticked";
    }
}

export function findNotes(notes: readonly Note[], query: Query): Hit[] {
    const {created, edited, folder, having, isTitleOnly, order, text} = query;
    const terms = termsOf(text);
    const hasAll = (body: string) => terms.every((term) => startOf([term]).test(body));
    const newest = (day: "created" | "edited") => (a: Hit, b: Hit) =>
        `${b.note[day]} ${b.note.time}`.localeCompare(`${a.note[day]} ${a.note.time}`, "en");
    const hits = notes
        .filter(
            (note) =>
                (folder === undefined || (note.folder ?? "notes") === folder) &&
                (having === undefined || has(note, having)) &&
                (created === undefined || isWithin(created, note.created)) &&
                (edited === undefined || isWithin(edited, note.edited)),
        )
        .flatMap((note): Hit[] => {
            const names = note.files.map(({name}) => name).join(" ");

            if (hasAll(isTitleOnly ? note.title : `${note.title} ${note.text} ${names}`)) {
                return [{note, pieces: markFound(note.text, text)}];
            }
            const file = note.files.find((file) => !isTitleOnly && hasAll(file.text ?? ""));

            return file ? [{file: file.name, note, pieces: markFound(file.text ?? "", text)}] : [];
        })
        .toSorted(newest(order === "Newest" ? "created" : "edited"));
    // Words in a title count more than words in the text, and files come last.
    const rank = ({file, note}: Hit) => (file ? 2 : hasAll(note.title) ? 0 : 1);

    return order === "Best match" && terms.length > 0
        ? hits.toSorted((a, b) => rank(a) - rank(b))
        : hits;
}
