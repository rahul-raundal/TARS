"use client";

import type {Property, Row} from "./model";
import type {Group} from "./rules";

import {Plus} from "@gravity-ui/icons";

import {cn} from "@/utils/cn";

import {titleOf} from "./model";
import {useDrag} from "./use-drag";
import {CellValue, Tag} from "./values";

interface CardProps {
    /** Without the title, which every card has. */
    properties: readonly Property[];
    row: Row;
}

/** The title of a row and its properties that are not empty. */
export function CardText({properties, row}: CardProps) {
    return (
        <span className="flex min-w-0 flex-col gap-1.5 p-2.5">
            <span className="font-medium">{titleOf(row)}</span>
            {properties
                .filter(({id, type}) => type !== "title" && row.cells[id] !== undefined)
                .map((property) => (
                    <span key={property.id} className="min-w-0 text-[13px]" title={property.name}>
                        <CellValue property={property} value={row.cells[property.id]} />
                    </span>
                ))}
        </span>
    );
}

interface BoardViewProps {
    groups: readonly Group[];
    hasColours: boolean;
    onAdd: (group: Group) => void;
    onMove: (row: string, from: string, to: string) => void;
    onOpen: (row: Row) => void;
    properties: readonly Property[];
}

/** Cards in a column for each group. */
export function BoardView({groups, hasColours, onAdd, onMove, onOpen, properties}: BoardViewProps) {
    const {drag, grab, label} = useDrag<{from: string; row: string}>(({from, row}, to) => {
        if (from !== to) onMove(row, from, to);
    });

    return (
        <div className="flex items-start gap-2 overflow-x-auto pb-2">
            {groups.map((group) => (
                <section
                    key={group.key}
                    aria-label={group.name}
                    className={cn(
                        "db-column flex w-48 shrink-0 flex-col gap-1.5 rounded-(--tars-radius) p-1.5",
                        drag?.over === group.key && "shadow-[inset_0_0_0_2px_var(--tars-mark)]",
                    )}
                    data-colour={hasColours && group.option ? "" : undefined}
                    data-drop={group.key}
                    style={
                        {
                            "--tint": `var(--tint-${group.option?.tint ?? "grey"})`,
                        } as React.CSSProperties
                    }
                >
                    <h4 className="flex h-7 items-center gap-1.5 px-1 font-normal">
                        {group.option ? (
                            <Tag
                                isStatus={group.option.group !== undefined}
                                option={group.option}
                            />
                        ) : (
                            group.name
                        )}
                        <span className="text-(--tars-faint)">{group.rows.length}</span>
                    </h4>
                    {group.rows.map((row) => (
                        <button
                            key={row.id}
                            className={cn(
                                "cursor-pointer rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover) text-start shadow-sm select-none hover:border-(--tars-faint)",
                                drag?.item.row === row.id && "opacity-40",
                            )}
                            type="button"
                            onClick={() => onOpen(row)}
                            onPointerDown={(event) =>
                                grab(event, {from: group.key, row: row.id}, titleOf(row))
                            }
                        >
                            <CardText properties={properties} row={row} />
                        </button>
                    ))}
                    <button
                        className="flex h-7 cursor-pointer items-center gap-1.5 rounded-(--tars-radius) px-1.5 text-(--tars-faint) hover:bg-(--tars-hover) hover:text-(--tars-ink)"
                        type="button"
                        onClick={() => onAdd(group)}
                    >
                        <Plus className="size-3.5" /> New
                    </button>
                </section>
            ))}
            {label}
        </div>
    );
}
