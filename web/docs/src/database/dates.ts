/** Days without times, for the examples with calendars. */

/** A day such as `2027-05-03`. Two of them compare like the days they are. */
export type Day = string;

const LENGTH = 86_400_000;

const read = (day: Day) => new Date(`${day}T00:00:00Z`);
const write = (date: Date): Day => date.toISOString().slice(0, 10);

export const addDays = (day: Day, count: number): Day =>
    write(new Date(read(day).getTime() + count * LENGTH));

export const daysBetween = (from: Day, to: Day): number =>
    Math.round((read(to).getTime() - read(from).getTime()) / LENGTH);

/** 0 is Monday and 6 is Sunday. */
export const weekday = (day: Day): number => (read(day).getUTCDay() + 6) % 7;

export const isWeekend = (day: Day): boolean => weekday(day) > 4;

export const monday = (day: Day): Day => addDays(day, -weekday(day));

export const firstOfMonth = (day: Day): Day => `${day.slice(0, 7)}-01`;

/** The first day of the month that is `count` months later. */
export function addMonths(day: Day, count: number): Day {
    const date = read(firstOfMonth(day));

    date.setUTCMonth(date.getUTCMonth() + count);

    return write(date);
}

/** The Mondays of the weeks that a month is in. */
export function weeksOfMonth(day: Day): Day[] {
    const last = addDays(addMonths(day, 1), -1);
    const weeks = [monday(firstOfMonth(day))];

    for (;;) {
        const next = addDays(weeks.at(-1) ?? day, 7);

        if (next > last) return weeks;
        weeks.push(next);
    }
}

const PATTERNS = {
    full: {day: "numeric", month: "long", year: "numeric"},
    longWeekday: {weekday: "long"},
    medium: {day: "numeric", month: "short", year: "numeric"},
    month: {month: "long", year: "numeric"},
    short: {day: "numeric", month: "short"},
    weekday: {weekday: "short"},
} satisfies Record<string, Intl.DateTimeFormatOptions>;

/** `3 May 2027`, `May 2027`, `3 May` or `Mon`. */
export const showDay = (day: Day, pattern: keyof typeof PATTERNS = "full"): string =>
    read(day)
        .toLocaleDateString("en-GB", {...PATTERNS[pattern], timeZone: "UTC"})
        // Tars writes three letters for every month.
        .replace("Sept ", "Sep ")
        .replace(/Sept$/, "Sep");

/** The day on the clock of the reader. Only for the browser, as the site is made on another day. */
export function thisDay(): Day {
    const now = new Date();

    return write(new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())));
}
