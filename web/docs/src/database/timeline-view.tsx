"use client";

import type {KeyboardEvent, PointerEvent} from "react";

import type {Day} from "./dates";
import type {Dates, Row, Rows} from "./model";

import {useEffect, useRef, useState} from "react";

import {cn} from "@/utils/cn";

import {addDays, daysBetween, isWeekend, showDay} from "./dates";
import {isList, titleOf} from "./model";
import {datesOf, lastDay, moveDates, resizeDates} from "./schedule";
import {useDrag} from "./use-drag";

/** How wide a day is. */
const SCALES = {Month: 20, Week: 64, "2 weeks": 40};

export type Scale = keyof typeof SCALES;

export const SCALE_NAMES: readonly Scale[] = ["Week", "2 weeks", "Month"];

const LINE = 36;
const SIDE = 150;
const DAYS = 49;

type Part = "all" | "end" | "start";

interface Move {
    readonly days: number;
    readonly id: string;
    readonly part: Part;
}

const changed = (dates: Dates, {days, part}: Move): Dates =>
    part === "all" ? moveDates(dates, days) : resizeDates(dates, part, days);

interface TimelineViewProps {
    /** The first day. It is a Monday. */
    from: Day;
    onDates: (row: string, dates: Dates) => void;
    /** Makes the second row wait for the first one. */
    onLink?: (row: string, next: string) => void;
    onOpen?: (row: Row) => void;
    rows: Rows;
    scale: Scale;
}

/** Bars from the first to the last day of the property `date`. */
export function TimelineView({from, onDates, onLink, onOpen, rows, scale}: TimelineViewProps) {
    const area = useRef<HTMLDivElement>(null);
    const start = useRef({hasMoved: false, x: 0});
    const [move, setMove] = useState<Move | null>(null);
    const {drag, grab, label} = useDrag<string>((row, next) => {
        if (row !== next) onLink?.(row, next);
    });
    const width = SCALES[scale];
    const days = Array.from({length: DAYS}, (_, index) => addDays(from, index));

    // Shows the first bar with some room before it, whatever the scale.
    useEffect(() => {
        const first = rows.flatMap((row) => datesOf(row, "date")?.start ?? []).sort()[0];

        if (first !== undefined) {
            area.current?.scrollTo({left: (daysBetween(from, first) - 1) * width});
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps -- a moved bar must not scroll it
    }, [width]);

    const grabBar = (event: PointerEvent<HTMLElement>, id: string, part: Part) => {
        if (event.button !== 0) return;
        event.stopPropagation();
        event.currentTarget.setPointerCapture(event.pointerId);
        start.current = {hasMoved: false, x: event.clientX};
        setMove({days: 0, id, part});
    };

    const dragBar = (event: PointerEvent<HTMLElement>) => {
        if (!move || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
        const days = Math.round((event.clientX - start.current.x) / width);

        if (days !== 0) start.current.hasMoved = true;
        if (days !== move.days) setMove({...move, days});
    };

    const dropBar = () => {
        const row = rows.find(({id}) => id === move?.id);
        const dates = row && datesOf(row, "date");

        if (move && dates && move.days !== 0) onDates(move.id, changed(dates, move));
        setMove(null);
    };

    const press = (event: KeyboardEvent, row: Row, dates: Dates) => {
        const days = {ArrowLeft: -1, ArrowRight: 1}[event.key];

        start.current.hasMoved = false;
        if (days === undefined) return;
        event.preventDefault();
        onDates(row.id, changed(dates, {days, id: row.id, part: event.shiftKey ? "end" : "all"}));
    };

    const shownDates = (row: Row) => {
        const dates = datesOf(row, "date");

        return dates && move?.id === row.id ? changed(dates, move) : dates;
    };
    const left = (day: Day) => daysBetween(from, day) * width;

    const months = days
        .filter((day, index) => index === 0 || day.endsWith("-01"))
        .map((first) => ({
            count: days.filter((day) => day.slice(0, 7) === first.slice(0, 7)).length,
            first,
        }));

    const arrows = rows.flatMap((row, index) => {
        const own = shownDates(row);
        const blockers = row.cells["waitsFor"];

        if (!own || !isList(blockers)) return [];

        return blockers.flatMap((id) => {
            const at = rows.findIndex((row) => row.id === id);
            const blocker = rows[at] && shownDates(rows[at]);

            if (!blocker) return [];
            const [x1, y1] = [left(lastDay(blocker)) + width, (at + 0.5) * LINE];
            const [x2, y2] = [left(own.start), (index + 0.5) * LINE];
            const middle = y1 + (y2 > y1 ? LINE / 2 : -LINE / 2);

            return [
                {
                    id: `${id}-${row.id}`,
                    path: `M${x1} ${y1}h8V${middle}H${x2 - 10}V${y2}h6`,
                    tip: `M${x2 - 7} ${y2 - 4}l5 4-5 4`,
                },
            ];
        });
    });

    return (
        <div
            ref={area}
            className="overflow-x-auto rounded-(--tars-radius) border border-(--tars-line)"
        >
            <div className="relative" style={{width: SIDE + DAYS * width}}>
                <div className="flex h-11 border-b border-(--tars-line) text-xs text-(--tars-faint)">
                    <span
                        className="db-side sticky start-0 z-3 shrink-0 self-stretch px-2.5 pt-5"
                        style={{width: SIDE}}
                    >
                        Name
                    </span>
                    {months.map(({count, first}) => (
                        <span
                            key={first}
                            className="absolute top-0.5"
                            style={{insetInlineStart: SIDE + left(first), width: count * width}}
                        >
                            <span
                                className="sticky px-1.5 font-medium whitespace-nowrap text-(--tars-ink)"
                                style={{insetInlineStart: SIDE}}
                            >
                                {showDay(first, "month")}
                            </span>
                        </span>
                    ))}
                    {days.map((day, index) => (
                        <span key={day} className="relative shrink-0" style={{width}}>
                            {scale !== "Month" || index % 7 === 0 ? (
                                <span className="absolute inset-x-0 bottom-1 text-center">
                                    {Number(day.slice(8))}
                                </span>
                            ) : null}
                        </span>
                    ))}
                </div>
                {rows.map((row) => {
                    const dates = shownDates(row);

                    return (
                        <div
                            key={row.id}
                            className={cn(
                                "group/line relative flex border-b border-(--tars-line) last:border-b-0",
                                drag?.over === row.id && "bg-(--tars-selected)",
                            )}
                            data-drop={onLink ? row.id : undefined}
                            style={{height: LINE}}
                        >
                            <span
                                className="db-side sticky start-0 z-3 flex shrink-0 items-center px-2.5 font-medium"
                                style={{width: SIDE}}
                            >
                                <span className="truncate">{titleOf(row)}</span>
                            </span>
                            {days.map((day) => (
                                <span
                                    key={day}
                                    className={cn("shrink-0", isWeekend(day) && "db-weekend")}
                                    style={{width}}
                                />
                            ))}
                            {dates ? (
                                <div
                                    className="absolute inset-y-1.5 touch-none"
                                    style={{
                                        insetInlineStart: SIDE + left(dates.start) + 1,
                                        width: left(lastDay(dates)) - left(dates.start) + width - 2,
                                    }}
                                >
                                    <button
                                        aria-label={`${titleOf(row)}, from ${showDay(dates.start)} to ${showDay(lastDay(dates))}`}
                                        className="absolute inset-0 cursor-grab touch-none rounded-[5px] border border-(--tars-faint) bg-(--tars-popover) shadow-sm select-none"
                                        type="button"
                                        onClick={() => {
                                            if (!start.current.hasMoved) onOpen?.(row);
                                        }}
                                        onKeyDown={(event) => press(event, row, dates)}
                                        onLostPointerCapture={dropBar}
                                        onPointerDown={(event) => grabBar(event, row.id, "all")}
                                        onPointerMove={dragBar}
                                    />
                                    {(["start", "end"] as const).map((part) => (
                                        <span
                                            key={part}
                                            className={cn(
                                                "absolute inset-y-0 w-2 cursor-ew-resize touch-none",
                                                part === "start" ? "start-0" : "end-0",
                                            )}
                                            onLostPointerCapture={dropBar}
                                            onPointerDown={(event) => grabBar(event, row.id, part)}
                                            onPointerMove={dragBar}
                                        />
                                    ))}
                                    <span className="pointer-events-none absolute inset-y-0 start-2 flex items-center text-xs font-medium whitespace-nowrap">
                                        {titleOf(row)}
                                    </span>
                                    {onLink ? (
                                        <span
                                            className="absolute -end-4 top-1/2 z-2 size-3 -translate-y-1/2 cursor-grab rounded-full border-2 border-(--tars-mark) bg-(--tars-popover) opacity-0 group-hover/line:opacity-100"
                                            title="Drag to what waits for it"
                                            onPointerDown={(event) =>
                                                grab(event, row.id, `${titleOf(row)} blocks…`)
                                            }
                                        />
                                    ) : null}
                                </div>
                            ) : null}
                        </div>
                    );
                })}
                {arrows.length > 0 ? (
                    <svg
                        aria-hidden
                        className="pointer-events-none absolute top-11 z-1 overflow-visible"
                        fill="none"
                        height={rows.length * LINE}
                        stroke="var(--tars-mark)"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeWidth="1.5"
                        style={{insetInlineStart: SIDE}}
                        width={DAYS * width}
                    >
                        {arrows.map(({id, path, tip}) => (
                            <path key={id} d={path + tip} />
                        ))}
                    </svg>
                ) : null}
            </div>
            {label}
        </div>
    );
}
