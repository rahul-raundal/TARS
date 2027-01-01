/** How dates are put on a calendar and move each other, by the rules of `crates/tars_data`. */

import type {Day} from "./dates";
import type {Dates, Row, Rows} from "./model";

import {addDays, daysBetween, isWeekend} from "./dates";
import {isDates, isList, setCell} from "./model";

export const lastDay = ({end, start}: Dates): Day => end ?? start;

export const moveDates = ({end, start}: Dates, days: number): Dates =>
    end === undefined
        ? {start: addDays(start, days)}
        : {end: addDays(end, days), start: addDays(start, days)};

/** Moves one edge. An end never goes before the start. */
export function resizeDates(dates: Dates, edge: "end" | "start", days: number): Dates {
    const last = lastDay(dates);

    if (edge === "start") {
        const start = addDays(dates.start, days);

        return start >= last ? {start: last} : {end: last, start};
    }
    const end = addDays(last, days);

    return end <= dates.start ? {start: dates.start} : {end, start: dates.start};
}

/** Where an item is in a week. */
export interface Lane {
    readonly first: number;
    readonly fromBefore: boolean;
    readonly goesOn: boolean;
    readonly lane: number;
    readonly last: number;
    readonly row: Row;
}

export const datesOf = (row: Row, property: string): Dates | undefined => {
    const value = row.cells[property];

    return isDates(value) ? value : undefined;
};

/** Puts the items of a week below each other where they would overlap. */
export function lanesOf(week: Day, rows: Rows, property: string): Lane[] {
    const taken: boolean[][] = [];
    const items = rows
        .flatMap((row) => {
            const dates = datesOf(row, property);

            if (!dates) return [];
            const start = daysBetween(week, dates.start);
            const end = daysBetween(week, lastDay(dates));

            return end < 0 || start > 6 ? [] : [{end, row, start}];
        })
        // Longer items first, so that they stay in one line.
        .sort(
            (a, b) =>
                Math.max(a.start, 0) - Math.max(b.start, 0) || b.end - b.start - a.end + a.start,
        );

    return items.map(({end, row, start}) => {
        const [first, last] = [Math.max(start, 0), Math.min(end, 6)];
        const isFree = (days: boolean[]) => !days.slice(first, last + 1).includes(true);
        let lane = taken.findIndex(isFree);

        if (lane < 0) lane = taken.push(Array.from({length: 7}, () => false)) - 1;
        taken[lane]?.fill(true, first, last + 1);

        return {first, fromBefore: start < 0, goesOn: end > 6, lane, last, row};
    });
}

export const SHIFTS = [
    "Shift only when dates overlap",
    "Shift & maintain time between items",
    "Do not automatically shift",
] as const;

export type Shift = (typeof SHIFTS)[number];

/** Goes on to Monday, or back to Friday. */
function offWeekend(day: Day, step: -1 | 1): Day {
    let moved = day;

    while (isWeekend(moved)) moved = addDays(moved, step);

    return moved;
}

function shifted(dates: Dates, by: number, avoidWeekends: boolean): Dates {
    const moved = moveDates(dates, by);

    if (!avoidWeekends) return moved;
    const start = offWeekend(moved.start, by < 0 ? -1 : 1);

    if (moved.end === undefined) return {start};

    // An end that has to leave the weekend leaves it forward, so it is never before the start.
    return {end: offWeekend(addDays(moved.end, daysBetween(moved.start, start)), 1), start};
}

interface ShiftSettings {
    readonly avoidWeekends: boolean;
    readonly how: Shift;
}

/** The rows after the dates of one of them changed, and with them those of the rows that wait. */
export function setDates(
    rows: Rows,
    id: string,
    dates: Dates,
    {avoidWeekends, how}: ShiftSettings,
): Rows {
    const now = new Map(rows.map((row) => [row.id, datesOf(row, "date")]));
    const old = now.get(id);

    now.set(id, dates);
    if (old && how !== "Do not automatically shift") {
        // Rows that were looked at, and those among them that have new dates.
        const moved = new Set([id]);
        const changed = new Set([id]);
        const gap = daysBetween(lastDay(old), lastDay(dates));
        const blockersOf = ({cells}: Row) => (isList(cells["waitsFor"]) ? cells["waitsFor"] : []);
        const waiting = new Map(rows.map((row) => [row.id, row]));

        // Every row once, and only after the rows it waits for. Rows that wait for each
        // other are left out, so this always ends.
        waiting.delete(id);
        for (let found = true; found;) {
            const next = [...waiting.values()].find((row) => {
                const blockers = blockersOf(row);

                return (
                    blockers.some((blocker) => moved.has(blocker)) &&
                    !blockers.some((blocker) => waiting.has(blocker) && isAfter(blocker))
                );
            });

            found = next !== undefined;
            if (!next) break;
            waiting.delete(next.id);
            moved.add(next.id);
            const own = now.get(next.id);

            if (!own) continue;
            const free = blockersOf(next)
                .filter((blocker) => changed.has(blocker))
                .flatMap((blocker) => now.get(blocker) ?? [])
                .map((blocker) => addDays(lastDay(blocker), 1))
                .sort()
                .at(-1);
            const by =
                how === "Shift & maintain time between items"
                    ? gap
                    : Math.max(0, free === undefined ? 0 : daysBetween(own.start, free));

            if (by === 0) continue;
            now.set(next.id, shifted(own, by, avoidWeekends));
            changed.add(next.id);
        }

        /** Whether a row waits for the one that moved, directly or not. */
        function isAfter(from: string, seen = new Set<string>()): boolean {
            const row = rows.find((row) => row.id === from);

            if (!row || seen.has(from)) return false;
            seen.add(from);

            return blockersOf(row).some((blocker) => blocker === id || isAfter(blocker, seen));
        }
    }

    return rows.map((row) => {
        const dates = now.get(row.id);

        return dates === datesOf(row, "date") ? row : setCell(row, "date", dates);
    });
}
