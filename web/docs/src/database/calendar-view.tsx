"use client";

import type {PointerEvent} from "react";

import type {Day} from "./dates";
import type {Dates, Row, Rows} from "./model";
import type {Lane} from "./schedule";

import {ChevronLeft, ChevronRight, Plus} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {DemoButton} from "@/demos/demo-button";
import {useMounted} from "@/lib/use-mounted";
import {cn} from "@/utils/cn";

import {
    addDays,
    addMonths,
    daysBetween,
    isWeekend,
    monday,
    showDay,
    thisDay,
    weeksOfMonth,
} from "./dates";
import {CommandMenu} from "./menu";
import {titleOf} from "./model";
import {datesOf, lanesOf, moveDates} from "./schedule";
import {useDrag} from "./use-drag";

export const SPANS = ["Month", "Week"] as const;

const HEAD = 28;
const LINE = 25;

interface CalendarViewProps {
    hasWeekends: boolean;
    onAdd: (day: Day) => void;
    onMove: (row: string, dates: Dates) => void;
    onOpen: (row: Row) => void;
    rows: Rows;
    span: (typeof SPANS)[number];
    /** A day in the month that is shown first. */
    start: Day;
}

/** The rows on the days of their property `date`. */
export function CalendarView({
    hasWeekends,
    onAdd,
    onMove,
    onOpen,
    rows,
    span,
    start,
}: CalendarViewProps) {
    const [around, setAround] = useState(start);
    const today = useMounted() ? thisDay() : undefined;
    const weeks = span === "Month" ? weeksOfMonth(around) : [monday(around)];
    const columns = hasWeekends ? 7 : 5;
    const withoutDate = rows.filter((row) => !datesOf(row, "date"));
    const {drag, grab, label} = useDrag<{from: Day; row: Row}>(({from, row}, day) => {
        const dates = datesOf(row, "date");
        const days = daysBetween(from, day);

        if (dates && days !== 0) onMove(row.id, moveDates(dates, days));
    });

    const step = (by: -1 | 1) =>
        setAround(span === "Month" ? addMonths(around, by) : addDays(around, by * 7));

    const grabItem = (event: PointerEvent<HTMLElement>, {first, last, row}: Lane, week: Day) => {
        const {left, width} = event.currentTarget.getBoundingClientRect();
        const share = (event.clientX - left) / width;
        const day = first + Math.floor(share * (Math.min(last, columns - 1) + 1 - first));

        grab(event, {from: addDays(week, day), row}, titleOf(row));
    };

    return (
        <div>
            <div className="flex items-center gap-1 pb-1.5">
                <h4 aria-live="polite" className="flex-1 font-semibold">
                    {span === "Month"
                        ? showDay(around, "month")
                        : `${showDay(monday(around), "short")} – ${showDay(addDays(monday(around), 6))}`}
                </h4>
                {withoutDate.length > 0 ? (
                    <CommandMenu
                        commands={withoutDate.map((row) => ({
                            label: titleOf(row),
                            run: () => onOpen(row),
                        }))}
                        label="Without a date"
                    >
                        <Button className="h-7 cursor-pointer rounded-(--tars-radius) px-2 text-[13px] text-(--tars-faint) hover:bg-(--tars-hover)">
                            No date ({withoutDate.length})
                        </Button>
                    </CommandMenu>
                ) : null}
                <DemoButton aria-label="Before" onClick={() => step(-1)}>
                    <ChevronLeft />
                </DemoButton>
                <DemoButton onClick={() => setAround(thisDay())}>Today</DemoButton>
                <DemoButton aria-label="After" onClick={() => step(1)}>
                    <ChevronRight />
                </DemoButton>
            </div>
            <div className="overflow-x-auto">
                <div className="min-w-[560px]">
                    <div className="flex pb-1 text-center text-xs text-(--tars-faint)">
                        {Array.from({length: columns}, (_, day) => (
                            <span key={day} className="flex-1">
                                {showDay(addDays(weeks[0] ?? around, day), "weekday")}
                            </span>
                        ))}
                    </div>
                    <div className="border-s border-t border-(--tars-line)">
                        {weeks.map((week) => {
                            const lanes = lanesOf(week, rows, "date").filter(
                                ({first}) => first < columns,
                            );
                            const lines = Math.max(0, ...lanes.map(({lane}) => lane + 1));

                            return (
                                <div
                                    key={week}
                                    className="relative flex"
                                    style={{
                                        minHeight: Math.max(
                                            span === "Month" ? 82 : 240,
                                            HEAD + lines * LINE + 6,
                                        ),
                                    }}
                                >
                                    {Array.from({length: columns}, (_, index) => {
                                        const day = addDays(week, index);
                                        const isOther =
                                            span === "Month" &&
                                            day.slice(0, 7) !== around.slice(0, 7);

                                        return (
                                            <div
                                                key={day}
                                                className={cn(
                                                    "group/day flex min-w-0 flex-1 items-start justify-between border-e border-b border-(--tars-line) p-0.5",
                                                    isWeekend(day) && "db-weekend",
                                                    drag?.over === day && "bg-(--tars-selected)",
                                                )}
                                                data-drop={day}
                                            >
                                                <button
                                                    aria-label={`New on ${showDay(day)}`}
                                                    className="grid size-6 cursor-pointer place-content-center rounded text-(--tars-faint) opacity-0 group-hover/day:opacity-100 hover:bg-(--tars-hover) focus-visible:opacity-100 pointer-coarse:opacity-60"
                                                    type="button"
                                                    onClick={() => onAdd(day)}
                                                >
                                                    <Plus className="size-3.5" />
                                                </button>
                                                <span
                                                    className={cn(
                                                        "min-w-6 rounded-full px-1 text-center text-xs leading-6",
                                                        isOther && "text-(--tars-faint) opacity-70",
                                                        day === today &&
                                                            "bg-(--tars-button) text-(--tars-on-button)",
                                                    )}
                                                >
                                                    {day.endsWith("-01")
                                                        ? showDay(day, "short")
                                                        : Number(day.slice(8))}
                                                </span>
                                            </div>
                                        );
                                    })}
                                    {lanes.map((lane) => {
                                        const {first, fromBefore, goesOn, last, row} = lane;
                                        const end = Math.min(last, columns - 1) + 1;

                                        return (
                                            <button
                                                key={row.id}
                                                className={cn(
                                                    "absolute cursor-pointer truncate border border-(--tars-line) bg-(--tars-popover) px-1.5 text-start text-xs font-medium shadow-sm select-none hover:border-(--tars-faint)",
                                                    fromBefore || "rounded-s-[5px]",
                                                    goesOn || "rounded-e-[5px]",
                                                    drag?.item.row.id === row.id && "opacity-40",
                                                )}
                                                style={{
                                                    height: LINE - 3,
                                                    insetBlockStart: HEAD + lane.lane * LINE,
                                                    insetInlineStart: `calc(${(first / columns) * 100}% + 3px)`,
                                                    width: `calc(${((end - first) / columns) * 100}% - 6px)`,
                                                }}
                                                type="button"
                                                onClick={() => onOpen(row)}
                                                onPointerDown={(event) =>
                                                    grabItem(event, lane, week)
                                                }
                                            >
                                                {titleOf(row)}
                                            </button>
                                        );
                                    })}
                                </div>
                            );
                        })}
                    </div>
                </div>
            </div>
            {label}
        </div>
    );
}
