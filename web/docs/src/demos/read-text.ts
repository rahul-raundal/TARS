/** The parts of the examples that read what was typed, by the rules of Tars. */

const WEEKDAYS = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const UNITS = ["day", "week", "month", "year"] as const;

type Unit = (typeof UNITS)[number];

function move(today: Date, count: number, unit: Unit): Date {
    const date = new Date(today);

    if (unit === "day" || unit === "week") {
        date.setDate(date.getDate() + count * (unit === "week" ? 7 : 1));

        return date;
    }
    const months = date.getMonth() + count * (unit === "year" ? 12 : 1);
    const day = date.getDate();

    // The 31st becomes the last day of a shorter month.
    date.setDate(1);
    date.setMonth(months);
    date.setDate(Math.min(day, new Date(date.getFullYear(), date.getMonth() + 1, 0).getDate()));

    return date;
}

/** Reads a date such as `tomorrow` or `in 3 days`. A part of what `date_words.rs` knows. */
export function readDate(text: string, today: Date): Date | null {
    const words = text.trim().toLowerCase().split(/\s+/);
    const [first = "", second = "", third = ""] = words;
    const weekday = (name: string) =>
        name.length < 3 ? -1 : WEEKDAYS.findIndex((day) => day.startsWith(name));

    if (words.length === 1) {
        const days = {today: 0, tomorrow: 1, yesterday: -1}[first];

        if (days !== undefined) return move(today, days, "day");
        if (weekday(first) < 0) return null;

        return move(today, (weekday(first) - today.getDay() + 7) % 7, "day");
    }
    if (words.length === 2 && (first === "next" || first === "last")) {
        const unit = UNITS.find((unit) => unit !== "day" && unit === second);

        return unit ? move(today, first === "next" ? 1 : -1, unit) : null;
    }
    if (words.length === 3 && first === "in") {
        const count = /^(a|an|one)$/.test(second)
            ? 1
            : /^\d{1,3}$/.test(second)
              ? Number(second)
              : NaN;
        const unit = UNITS.find((unit) => unit === third || `${unit}s` === third);

        return unit && !Number.isNaN(count) ? move(today, count, unit) : null;
    }

    return null;
}

/** Text in pieces, some of which are tags. */
export function findTags(text: string): {isTag: boolean; text: string}[] {
    // A tag can't start inside a word, and has at least one letter.
    const tag = /(?<![\p{L}\p{N}/:.\-_\\#&])#(?=[\p{N}_-]*\p{L})[\p{L}\p{N}_-]+/gu;
    const pieces = [];
    let end = 0;

    for (const match of text.matchAll(tag)) {
        if (match.index > end) pieces.push({isTag: false, text: text.slice(end, match.index)});
        pieces.push({isTag: true, text: match[0]});
        end = match.index + match[0].length;
    }
    if (end < text.length) pieces.push({isTag: false, text: text.slice(end)});

    return pieces;
}

/** The steps of a diagram in one line, or `null` if the source is something else. */
export function readSteps(source: string): string[] | null {
    const [first = "", ...lines] = source
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean);

    if (!/^(graph|flowchart) LR$/.test(first) || lines.length === 0) return null;
    const names = new Map<string, string>();
    const order: string[] = [];

    for (const line of lines) {
        const ends = line.split(/\s*-->\s*/);

        if (ends.length < 2) return null;
        for (const [index, end] of ends.entries()) {
            const match = /^(\w+)(?:\[([^[\]]+)\])?$/.exec(end);
            const [, id, name] = match ?? [];

            if (id === undefined) return null;
            // Only what goes on from the last step can be drawn in one line.
            if (index === 0 && order.length > 0 && order.at(-1) !== id) return null;
            if (index > 0 && order.includes(id)) return null;
            if (!order.includes(id)) order.push(id);
            if (name !== undefined) names.set(id, name);
        }
    }

    return order.map((id) => names.get(id) ?? id);
}

export type Piece = {kind: "comment" | "keyword" | "number" | "plain" | "text"; text: string};

const CODE =
    /(?<comment>(?:\/\/|#).*)|(?<text>"[^"\n]*"?|`[^`]*`?)|(?<number>\b\d[\d_.]*\b)|(?<keyword>\b(?:async|await|const|def|else|export|fn|for|from|function|if|import|in|let|match|mut|pub|return|struct|use|while)\b)/g;

/** Code in pieces that get a colour each. */
export function colourCode(code: string): Piece[] {
    const pieces: Piece[] = [];
    let end = 0;

    for (const match of code.matchAll(CODE)) {
        const kind = (["comment", "text", "number", "keyword"] as const).find(
            (kind) => match.groups?.[kind] !== undefined,
        );

        if (match.index > end) pieces.push({kind: "plain", text: code.slice(end, match.index)});
        pieces.push({kind: kind ?? "plain", text: match[0]});
        end = match.index + match[0].length;
    }
    if (end < code.length) pieces.push({kind: "plain", text: code.slice(end)});

    return pieces;
}
