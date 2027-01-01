import type {Row, Rows} from "./model";

export const NESTINGS = [
    "Nested in toggle",
    "Flattened list",
    "Parents only",
    "Sub-items only",
] as const;

export type Nesting = (typeof NESTINGS)[number];

/** A row with its place under other rows. */
export interface NestedRow {
    readonly depth: number;
    readonly hasChildren: boolean;
    readonly row: Row;
}

/** The rows of a view. Only closed rows hide what is under them. */
export function nestRows(rows: Rows, nesting: Nesting, closed: readonly string[]): NestedRow[] {
    const flat = (rows: Rows) => rows.map((row) => ({depth: 0, hasChildren: false, row}));
    const hasParent = ({cells}: Row) => cells["parent"] !== undefined;

    switch (nesting) {
        case "Flattened list":
            return flat(rows);
        case "Parents only":
            return flat(rows.filter((row) => !hasParent(row)));
        case "Sub-items only":
            return flat(rows.filter(hasParent));
        case "Nested in toggle": {
            const under = (parent: string | undefined, depth: number): NestedRow[] =>
                rows
                    .filter(({cells}) => cells["parent"] === parent)
                    .flatMap((row) => {
                        const children = under(row.id, depth + 1);
                        const line = {depth, hasChildren: children.length > 0, row};

                        return closed.includes(row.id) ? [line] : [line, ...children];
                    });

            return under(undefined, 0);
        }
    }
}
