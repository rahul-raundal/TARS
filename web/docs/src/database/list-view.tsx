import type {Property, Row, Rows} from "./model";

import {File, Plus} from "@gravity-ui/icons";

import {Landscape} from "@/demos/landscape";
import {cn} from "@/utils/cn";

import {CardText} from "./board-view";
import {titleOf} from "./model";
import {CellValue} from "./values";

interface ViewProps {
    onAdd: () => void;
    onOpen: (row: Row) => void;
    properties: readonly Property[];
    rows: Rows;
}

/** Only the titles, with a few properties at the end of the line. */
export function ListView({onAdd, onOpen, properties, rows}: ViewProps) {
    return (
        <ul>
            {rows.map((row) => (
                <li key={row.id}>
                    <button
                        className="flex min-h-9 w-full cursor-pointer items-center gap-2 rounded-(--tars-radius) px-2 py-1 text-start hover:bg-(--tars-hover)"
                        type="button"
                        onClick={() => onOpen(row)}
                    >
                        <File aria-hidden className="size-4 shrink-0 text-(--tars-faint)" />
                        <span className="min-w-0 flex-1 truncate font-medium">{titleOf(row)}</span>
                        {properties
                            .filter(({id, type}) => type !== "title" && row.cells[id] !== undefined)
                            .map((property) => (
                                <span key={property.id} className="shrink-0 text-[13px]">
                                    <CellValue property={property} value={row.cells[property.id]} />
                                </span>
                            ))}
                    </button>
                </li>
            ))}
            <li>
                <button
                    className="flex h-9 cursor-pointer items-center gap-2 px-2 text-(--tars-faint) hover:text-(--tars-ink)"
                    type="button"
                    onClick={onAdd}
                >
                    <Plus className="size-4" /> New
                </button>
            </li>
        </ul>
    );
}

export const CARD_SIZES = ["Small", "Medium", "Large"] as const;
export const PREVIEWS = ["None", "Page cover", "Page content"] as const;

const LEAST = {Large: 240, Medium: 180, Small: 130};
const HEIGHT = {Large: "h-36", Medium: "h-28", Small: "h-20"};

interface GalleryViewProps extends ViewProps {
    preview: (typeof PREVIEWS)[number];
    size: (typeof CARD_SIZES)[number];
}

/** Cards side by side. */
export function GalleryView({onAdd, onOpen, preview, properties, rows, size}: GalleryViewProps) {
    return (
        <div
            className="grid gap-3"
            style={{gridTemplateColumns: `repeat(auto-fill, minmax(${LEAST[size]}px, 1fr))`}}
        >
            {rows.map((row, index) => {
                const body = row.cells["body"];

                return (
                    <button
                        key={row.id}
                        className="flex cursor-pointer flex-col overflow-hidden rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover) text-start shadow-sm hover:border-(--tars-faint)"
                        type="button"
                        onClick={() => onOpen(row)}
                    >
                        {preview === "None" ? null : (
                            <span
                                className={cn(
                                    "w-full shrink-0 overflow-hidden border-b border-(--tars-line) bg-(--tars-fill)",
                                    HEIGHT[size],
                                )}
                            >
                                {preview === "Page cover" ? (
                                    <Landscape
                                        className="size-full object-cover"
                                        style={{filter: `hue-rotate(${index * 47}deg)`}}
                                    />
                                ) : (
                                    <span className="line-clamp-4 p-2.5 text-xs text-(--tars-faint)">
                                        {typeof body === "string" ? body : null}
                                    </span>
                                )}
                            </span>
                        )}
                        <CardText properties={properties} row={row} />
                    </button>
                );
            })}
            <button
                className="flex min-h-16 cursor-pointer items-center justify-center gap-1.5 rounded-(--tars-radius) border border-dashed border-(--tars-line) text-(--tars-faint) hover:text-(--tars-ink)"
                type="button"
                onClick={onAdd}
            >
                <Plus className="size-4" /> New
            </button>
        </div>
    );
}
