"use client";

import type {KeyboardEvent, MouseEvent, ReactNode} from "react";

import type {After} from "./cell-editor";
import type {Property, Row} from "./model";
import type {Group} from "./rules";
import type {SetCells} from "./use-database";

import {ChevronDown, ChevronRight, Grip, LayoutSideContentRight, Plus} from "@gravity-ui/icons";
import {useEffect, useRef, useState} from "react";
import {Button} from "react-aria-components";

import {DemoButton} from "@/demos/demo-button";
import {cn} from "@/utils/cn";

import {CellEditor} from "./cell-editor";
import {CommandMenu} from "./menu";
import {isAutomatic, titleOf} from "./model";
import {useDrag} from "./use-drag";
import {CellValue, PropertyName, Tag} from "./values";

const WIDTHS: Record<Property["type"], number> = {
    button: 130,
    checkbox: 80,
    date: 194,
    email: 170,
    formula: 130,
    "multi-select": 180,
    number: 72,
    relation: 180,
    rollup: 130,
    select: 110,
    status: 122,
    text: 180,
    title: 180,
    url: 170,
};

interface Place {
    readonly property: string;
    readonly row: string;
}

/** How a row is under another one. */
export interface Nest {
    readonly depth: number;
    readonly hasChildren: boolean;
    readonly isOpen: boolean;
}

interface TableViewProps {
    /** Shown below each column, such as a total. */
    foot?: (property: Property) => ReactNode;
    /** Colours the whole row. */
    colorOf?: (row: Row) => string | undefined;
    groups?: readonly Group[];
    label: string;
    nestOf?: (row: Row) => Nest;
    onAdd?: (group?: Group) => void;
    /** What the dots beside a row offer. */
    commandsOf?: (row: Row) => {label: string; run: () => void}[];
    onMove?: (from: string, to: string) => void;
    onOpen?: (row: Row) => void;
    onToggle?: (row: Row) => void;
    properties: readonly Property[];
    /** Draws the button of a row. */
    renderButton?: (row: Row) => ReactNode;
    rows: readonly Row[];
    set: SetCells;
}

/** The rows of a database as a table, with the keys of the app. */
export function TableView({
    colorOf,
    commandsOf,
    foot,
    groups,
    label,
    nestOf,
    onAdd,
    onMove,
    onOpen,
    onToggle,
    properties,
    renderButton,
    rows,
    set,
}: TableViewProps) {
    const table = useRef<HTMLTableElement>(null);
    const cell = useRef<HTMLTableCellElement>(null);
    const [selected, setSelected] = useState<Place | null>(null);
    const [isEditing, setIsEditing] = useState(false);
    /** The other end of the selected cells, if there is more than one. */
    const [anchor, setAnchor] = useState<Place | null>(null);
    const [closed, setClosed] = useState<readonly string[]>([]);
    /** After Esc, Tab leaves the table as it does on other pages. */
    const canLeave = useRef(false);
    const {drag, grab, label: dragLabel} = useDrag<string>((from, to) => onMove?.(from, to));

    const shown = groups
        ? groups.flatMap((group) => (closed.includes(group.key) ? [] : group.rows))
        : rows;
    const rowIds = shown.map(({id}) => id);
    const columnIds = properties.map(({id}) => id);

    const between = (ids: readonly string[], part: keyof Place): readonly string[] => {
        if (!selected) return [];
        const ends = [ids.indexOf(selected[part]), ids.indexOf((anchor ?? selected)[part])];

        return ids.slice(Math.min(...ends), Math.max(...ends) + 1);
    };
    const markedRows = between(rowIds, "row");
    const markedColumns = between(columnIds, "property");

    // The cell gets the focus when it is selected, and again when its editor closes.
    useEffect(() => {
        if (selected && !isEditing) cell.current?.focus({preventScroll: false});
    }, [isEditing, selected]);

    const moved = (ids: readonly string[], id: string, by: number) =>
        ids[Math.min(Math.max(ids.indexOf(id) + by, 0), ids.length - 1)] ?? id;

    const move = (across: number, down: number, extends_ = false) => {
        const from = selected ?? {property: columnIds[0] ?? "", row: rowIds[0] ?? ""};

        setAnchor(extends_ ? (anchor ?? from) : null);
        setSelected({
            property: moved(columnIds, from.property, across),
            row: moved(rowIds, from.row, down),
        });
    };

    const close = (after: After) => {
        setIsEditing(false);
        if (after === "leave") setSelected(null);
        if (after === "down") move(0, 1);
        if (after === "next") move(1, 0);
        if (after === "previous") move(-1, 0);
        canLeave.current = after === "stay";
    };

    const edit = (row: Row, property: Property) => {
        canLeave.current = false;
        if (isAutomatic(property) || property.type === "button") return;
        if (property.type === "checkbox") {
            const ids = markedRows.includes(row.id) ? markedRows : [row.id];

            set(ids, property.id, row.cells[property.id] !== true);
        } else setIsEditing(true);
    };

    const click = (event: MouseEvent, row: Row, property: Property) => {
        const place = {property: property.id, row: row.id};

        if (isEditing && selected?.row === place.row && selected.property === place.property) {
            return;
        }
        if (event.shiftKey && selected) {
            setAnchor(anchor ?? selected);
            setSelected(place);

            return;
        }
        setAnchor(null);
        setSelected(place);
        edit(row, property);
    };

    /** Copies the first cell down. A single cell takes what is above it. */
    const fillDown = () => {
        const above = rowIds[rowIds.indexOf(markedRows[0] ?? "") - 1];
        const source = markedRows.length > 1 ? markedRows[0] : above;
        const from = shown.find(({id}) => id === source);
        const [property] = markedColumns;

        if (from && property !== undefined) set(markedRows, property, from.cells[property]);
    };

    const press = (event: KeyboardEvent) => {
        // Buttons inside the table keep their own keys.
        if (!(event.target instanceof HTMLTableCellElement) || !selected) return;
        const {ctrlKey, key, shiftKey} = event;
        const row = shown.find(({id}) => id === selected.row);
        const property = properties.find(({id}) => id === selected.property);
        const step = {
            ArrowDown: [0, 1],
            ArrowLeft: [-1, 0],
            ArrowRight: [1, 0],
            ArrowUp: [0, -1],
        }[key];

        if (key === "Escape") {
            canLeave.current = true;
            setAnchor(null);

            return;
        }
        if (key === "Tab") {
            const isEnd =
                moved(columnIds, selected.property, shiftKey ? -1 : 1) === selected.property;

            if (canLeave.current) {
                // The browser goes on from here, so the buttons of the other rows are skipped.
                const stops = [
                    ...(table.current?.querySelectorAll<HTMLElement>("button, [tabindex='0']") ??
                        []),
                ].filter((stop) => stop.checkVisibility({visibilityProperty: true}));

                stops.at(shiftKey ? 0 : -1)?.focus({preventScroll: true});
            }
            if (canLeave.current || isEnd) return;
            event.preventDefault();
            move(shiftKey ? -1 : 1, 0);
        } else if (step) {
            event.preventDefault();
            move(step[0] ?? 0, step[1] ?? 0, shiftKey);
        } else if (key === "Enter" && row && property) {
            event.preventDefault();
            setAnchor(null);
            edit(row, property);
        } else if (key === "Delete" || key === "Backspace") {
            event.preventDefault();
            const [column] = markedColumns;

            if (column !== undefined && property && !isAutomatic(property)) {
                set(markedRows, column, undefined);
            }
        } else if (ctrlKey && key.toLowerCase() === "d") {
            event.preventDefault();
            fillDown();
        } else return;
        canLeave.current = false;
    };

    const renderRow = (row: Row, group?: Group) => {
        const nest = nestOf?.(row);
        const key = `${group?.key ?? ""}/${row.id}`;
        const commands = commandsOf?.(row) ?? [];

        return (
            <tr
                key={key}
                className={cn("group/row", drag?.over === row.id && "db-drop")}
                data-drop={onMove ? row.id : undefined}
                style={{background: colorOf?.(row)}}
            >
                {commandsOf ? (
                    <td className="db-gutter">
                        <CommandMenu commands={commands} label={titleOf(row)}>
                            <Button
                                aria-label={`Menu of ${titleOf(row)}`}
                                className="grid h-6 w-5 cursor-grab place-content-center rounded text-(--tars-faint) opacity-0 group-hover/row:opacity-100 hover:bg-(--tars-hover) focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100"
                                onPointerDownCapture={(event) => {
                                    if (onMove) grab(event, row.id, titleOf(row));
                                }}
                            >
                                <Grip aria-hidden className="size-3.5" />
                            </Button>
                        </CommandMenu>
                    </td>
                ) : null}
                {properties.map((property, column) => {
                    const isSelected =
                        selected?.row === row.id && selected.property === property.id;
                    const isMarked =
                        anchor !== null &&
                        markedRows.includes(row.id) &&
                        markedColumns.includes(property.id);
                    const isFirst = column === 0 && row.id === rowIds[0];

                    return (
                        <td
                            key={property.id}
                            ref={isSelected ? cell : undefined}
                            aria-label={column === 0 ? titleOf(row) : undefined}
                            aria-selected={isSelected || isMarked}
                            className={cn(
                                "db-cell",
                                isMarked && "bg-(--tars-selection)",
                                property.type === "title" && "db-title",
                            )}
                            role="gridcell"
                            tabIndex={isSelected || (!selected && isFirst) ? 0 : -1}
                            onClick={(event) => click(event, row, property)}
                            onFocus={({target}) => {
                                if (!selected && target instanceof HTMLTableCellElement) {
                                    setSelected({property: property.id, row: row.id});
                                }
                            }}
                        >
                            <div
                                className="flex min-w-0 items-center gap-1"
                                style={{
                                    paddingInlineStart:
                                        nest && column === 0 ? nest.depth * 20 : undefined,
                                }}
                            >
                                {nest && column === 0 ? (
                                    <button
                                        aria-expanded={nest.isOpen}
                                        aria-label={`Sub-items of ${titleOf(row)}`}
                                        className={cn(
                                            "grid size-5 shrink-0 cursor-pointer place-content-center rounded text-(--tars-faint) hover:bg-(--tars-hover)",
                                            nest.hasChildren || "invisible",
                                        )}
                                        type="button"
                                        onClick={(event) => {
                                            event.stopPropagation();
                                            onToggle?.(row);
                                        }}
                                    >
                                        {nest.isOpen ? <ChevronDown /> : <ChevronRight />}
                                    </button>
                                ) : null}
                                <div className="min-w-0 flex-1">
                                    {property.type === "button" ? (
                                        renderButton?.(row)
                                    ) : (
                                        <CellValue
                                            property={property}
                                            value={row.cells[property.id]}
                                        />
                                    )}
                                </div>
                                {onOpen && property.type === "title" ? (
                                    <button
                                        aria-label={`Open ${titleOf(row)}`}
                                        className="absolute inset-y-1 end-1 flex cursor-pointer items-center gap-1 rounded border border-(--tars-line) bg-(--tars-popover) px-1.5 text-[11px] text-(--tars-faint) opacity-0 group-hover/row:opacity-100 hover:text-(--tars-ink) focus-visible:opacity-100 pointer-coarse:opacity-100"
                                        type="button"
                                        onClick={(event) => {
                                            event.stopPropagation();
                                            onOpen(row);
                                        }}
                                    >
                                        <LayoutSideContentRight className="size-3" />
                                        <span className="pointer-coarse:hidden">OPEN</span>
                                    </button>
                                ) : null}
                            </div>
                            {isSelected && isEditing ? (
                                <CellEditor
                                    anchor={cell}
                                    property={property}
                                    value={row.cells[property.id]}
                                    onChange={(value) => set([row.id], property.id, value)}
                                    onClose={close}
                                />
                            ) : null}
                        </td>
                    );
                })}
            </tr>
        );
    };

    const width = properties.reduce((width, {type}) => width + WIDTHS[type], commandsOf ? 24 : 0);
    const span = properties.length + (commandsOf ? 1 : 0);
    const newLine = (group?: Group) =>
        onAdd ? (
            <tr key={`new-${group?.key ?? ""}`}>
                <td className="p-0" colSpan={span}>
                    <button
                        className={cn(
                            "sticky start-0 flex h-8 cursor-pointer items-center gap-1.5 px-2 text-(--tars-faint) hover:text-(--tars-ink)",
                            commandsOf && "ms-6",
                        )}
                        type="button"
                        onClick={() => onAdd(group)}
                    >
                        <Plus className="size-3.5" /> New
                    </button>
                </td>
            </tr>
        ) : null;

    return (
        <div className="overflow-x-auto" data-takes-tab={selected ? "" : undefined}>
            <table
                ref={table}
                aria-label={label}
                aria-multiselectable
                className="db-table"
                role="grid"
                style={{width}}
                onBlur={({currentTarget, relatedTarget}) => {
                    if (!isEditing && !currentTarget.contains(relatedTarget)) {
                        setSelected(null);
                        setAnchor(null);
                    }
                }}
                onKeyDown={press}
            >
                <colgroup>
                    {commandsOf ? <col style={{width: 24}} /> : null}
                    {properties.map(({id, type}) => (
                        <col key={id} style={{width: WIDTHS[type]}} />
                    ))}
                </colgroup>
                <thead>
                    <tr>
                        {commandsOf ? <td className="db-gutter" /> : null}
                        {properties.map((property) => (
                            <th key={property.id} scope="col">
                                <PropertyName property={property} />
                            </th>
                        ))}
                    </tr>
                </thead>
                {groups ? (
                    groups.map((group) => {
                        const isOpen = !closed.includes(group.key);

                        return (
                            <tbody key={group.key}>
                                <tr>
                                    <th className="db-group" colSpan={span} scope="rowgroup">
                                        <DemoButton
                                            aria-expanded={isOpen}
                                            className="sticky start-0"
                                            onClick={() =>
                                                setClosed(
                                                    isOpen
                                                        ? [...closed, group.key]
                                                        : closed.filter((key) => key !== group.key),
                                                )
                                            }
                                        >
                                            {isOpen ? <ChevronDown /> : <ChevronRight />}
                                            {group.option ? (
                                                <Tag
                                                    isStatus={group.option.group !== undefined}
                                                    option={group.option}
                                                />
                                            ) : (
                                                group.name
                                            )}
                                            <span className="text-(--tars-faint)">
                                                {group.rows.length}
                                            </span>
                                        </DemoButton>
                                    </th>
                                </tr>
                                {isOpen ? group.rows.map((row) => renderRow(row, group)) : null}
                                {isOpen ? newLine(group) : null}
                            </tbody>
                        );
                    })
                ) : (
                    <tbody>
                        {rows.map((row) => renderRow(row))}
                        {newLine()}
                    </tbody>
                )}
                {foot ? (
                    <tfoot>
                        <tr>
                            {commandsOf ? <td className="db-gutter" /> : null}
                            {properties.map((property) => (
                                <td key={property.id} className="p-0">
                                    {foot(property)}
                                </td>
                            ))}
                        </tr>
                    </tfoot>
                ) : null}
            </table>
            {dragLabel}
        </div>
    );
}
