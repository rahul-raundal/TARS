import type {Kind} from "./blocks";

interface MenuItem {
    readonly kind: Kind;
    readonly label: string;
    /** Other words that find it. */
    readonly words: string;
    readonly symbol: string;
    readonly keys: string;
}

/** The part of the `/` menu that the examples can do, as in `menu.rs`. */
export const MENU: readonly MenuItem[] = [
    {keys: "Ctrl+Shift+0", kind: "text", label: "Text", symbol: "T", words: "plain paragraph"},
    {keys: "Ctrl+Shift+1", kind: "h1", label: "Heading 1", symbol: "H1", words: "h1 title #"},
    {keys: "Ctrl+Shift+2", kind: "h2", label: "Heading 2", symbol: "H2", words: "h2 ##"},
    {keys: "Ctrl+Shift+3", kind: "h3", label: "Heading 3", symbol: "H3", words: "h3 ###"},
    {
        keys: "Ctrl+Shift+5",
        kind: "bullet",
        label: "Bulleted list",
        symbol: "•",
        words: "ul point unordered -",
    },
    {
        keys: "Ctrl+Shift+6",
        kind: "number",
        label: "Numbered list",
        symbol: "1.",
        words: "ol ordered 1.",
    },
    {
        keys: "Ctrl+Shift+4",
        kind: "todo",
        label: "To-do list",
        symbol: "☐",
        words: "todo task checkbox checklist []",
    },
    {
        keys: "Ctrl+Shift+7",
        kind: "toggle",
        label: "Toggle list",
        symbol: "▸",
        words: "fold collapse >",
    },
    {keys: "", kind: "quote", label: "Quote", symbol: "❝", words: "citation blockquote"},
    {keys: "", kind: "callout", label: "Callout", symbol: "ⓘ", words: "note box info tip"},
    {keys: "", kind: "divider", label: "Divider", symbol: "—", words: "line rule separator ---"},
];

/** How well an item fits a search. Lower is better. */
function rank({label, words}: MenuItem, query: string): number | null {
    const name = label.toLowerCase();

    if (name.startsWith(query)) return 0;
    if (name.split(/[ -]/).some((word) => word.startsWith(query))) return 1;

    return words.split(" ").some((word) => word.startsWith(query)) ? 2 : null;
}

/** The items that fit a search, with the best first. */
export function searchMenu(query: string): MenuItem[] {
    const wanted = query.trim().toLowerCase();

    if (wanted === "") return [...MENU];

    return MENU.flatMap((item) => {
        const score = rank(item, wanted);

        return score === null ? [] : [{item, score}];
    })
        .sort((a, b) => a.score - b.score)
        .map(({item}) => item);
}

/** What was typed after a `/` that opens the menu, and where it is. */
export function findQuery(text: string, offset: number) {
    const match = /(?:^|\s)\/([^/\n]{0,30})$/.exec(text.slice(0, offset));

    if (match?.[1] === undefined) return null;

    return {end: offset, query: match[1], start: offset - match[1].length - 1};
}

/** The kind that a shortcut such as `Ctrl+Shift+4` turns a block into. */
export function kindOfKeys(keys: string): Kind | undefined {
    return keys === "" ? undefined : MENU.find((item) => item.keys === keys)?.kind;
}
