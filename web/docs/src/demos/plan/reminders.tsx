"use client";

import type {Day} from "@/database/dates";

import {Bell, ChevronLeft, ChevronRight} from "@gravity-ui/icons";
import {useState} from "react";

import {addDays, addMonths, showDay, weeksOfMonth} from "@/database/dates";
import {Pick} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {TODAY} from "@/notes/sample";
import {cn} from "@/utils/cn";

const DAY = 1440;
/** In minutes before the time. */
const WITH_TIME = {
    None: undefined,
    "At the time": 0,
    "5 minutes before": 5,
    "10 minutes before": 10,
    "15 minutes before": 15,
    "30 minutes before": 30,
    "1 hour before": 60,
    "2 hours before": 120,
    "1 day before": DAY,
    "2 days before": 2 * DAY,
} as const;
/** In minutes before nine in the morning. */
const WITHOUT_TIME = {
    None: undefined,
    "On the day, 09:00": 0,
    "1 day before, 09:00": DAY,
    "2 days before, 09:00": 2 * DAY,
    "1 week before, 09:00": 7 * DAY,
} as const;

const minutesOf = (time: string) => {
    const [hours = 0, minutes = 0] = time.split(":").map(Number);

    return hours * 60 + minutes;
};
const showMinutes = (minutes: number) =>
    [Math.floor(minutes / 60), minutes % 60].map((part) => String(part).padStart(2, "0")).join(":");
const nameDay = (day: Day) =>
    day === TODAY ? "Today" : day === addDays(TODAY, 1) ? "Tomorrow" : showDay(day);

/** A date with a reminder, and the box that changes it. */
export function RemindersDemo() {
    const [day, setDay] = useState<Day>(addDays(TODAY, 1));
    const [time, setTime] = useState<string | undefined>("09:30");
    const [remind, setRemind] = useState("10 minutes before");
    const [month, setMonth] = useState<Day>(TODAY);
    const [isOpen, setIsOpen] = useState(true);

    const choices: Record<string, number | undefined> =
        time === undefined ? WITHOUT_TIME : WITH_TIME;
    const before = choices[remind];
    const at = minutesOf(time ?? "09:00") - (before ?? 0);
    const noticeDay = addDays(day, Math.floor(at / DAY));
    const noticeTime = showMinutes(((at % DAY) + DAY) % DAY);

    return (
        <div className="tars-paper text-[15px]">
            <p className="tars-heading text-2xl">Errands</p>
            <p className="pt-2">
                Call the dentist{" "}
                <button
                    aria-expanded={isOpen}
                    className="cursor-pointer rounded bg-(--tars-fill) px-1.5 hover:bg-(--tars-hover)"
                    type="button"
                    onClick={() => setIsOpen(!isOpen)}
                >
                    {before === undefined ? null : (
                        <Bell aria-label="With a reminder" className="me-1 inline size-3.5" />
                    )}
                    {nameDay(day)}
                    {time === undefined ? "" : ` ${time}`}
                </button>
            </p>
            <div className="flex min-h-80 flex-wrap items-start gap-4 pt-2 text-[13px]">
                {isOpen ? (
                    <div aria-label="Date" className="db-box p-2!" role="group">
                        <div className="flex items-center">
                            <p className="flex-1 px-1 font-semibold">{showDay(month, "month")}</p>
                            <DemoButton
                                aria-label="Earlier"
                                onClick={() => setMonth(addMonths(month, -1))}
                            >
                                <ChevronLeft />
                            </DemoButton>
                            <DemoButton
                                aria-label="Later"
                                onClick={() => setMonth(addMonths(month, 1))}
                            >
                                <ChevronRight />
                            </DemoButton>
                        </div>
                        <div className="grid grid-cols-7">
                            {weeksOfMonth(month).flatMap((week) =>
                                Array.from({length: 7}, (_, index) => addDays(week, index)).map(
                                    (date) => (
                                        <DemoButton
                                            key={date}
                                            aria-label={showDay(date)}
                                            aria-pressed={date === day}
                                            className={cn(
                                                "px-0",
                                                date.slice(0, 7) !== month.slice(0, 7) &&
                                                    "text-(--tars-faint)",
                                                date === TODAY && "font-bold",
                                            )}
                                            onClick={() => setDay(date)}
                                        >
                                            {Number(date.slice(8))}
                                        </DemoButton>
                                    ),
                                ),
                            )}
                        </div>
                        <label className="flex cursor-pointer items-center justify-between px-1 py-1">
                            Include time
                            <input
                                checked={time !== undefined}
                                className="size-4 cursor-pointer accent-(--tars-mark)"
                                type="checkbox"
                                onChange={({target}) => {
                                    setTime(target.checked ? "09:00" : undefined);
                                    // The choices differ with and without a time.
                                    if (before !== undefined) {
                                        setRemind(
                                            target.checked ? "At the time" : "On the day, 09:00",
                                        );
                                    }
                                }}
                            />
                        </label>
                        {time === undefined ? null : (
                            <input
                                aria-label="Time"
                                className="db-field"
                                type="time"
                                value={time}
                                onChange={({target}) => {
                                    if (target.value !== "") setTime(target.value);
                                }}
                            />
                        )}
                        <div className="flex items-center justify-between gap-2 px-1 pt-2">
                            Remind
                            <Pick
                                label="Remind"
                                names={Object.keys(choices)}
                                picked={remind}
                                onPick={setRemind}
                            />
                        </div>
                    </div>
                ) : null}
                <div aria-live="polite" className="min-w-52 flex-1">
                    {before === undefined ? (
                        <p className="text-(--tars-faint)">No reminder.</p>
                    ) : (
                        <>
                            <p className="pb-2 text-(--tars-faint)">
                                {showDay(noticeDay, "longWeekday")}, {showDay(noticeDay)} at{" "}
                                {noticeTime}
                            </p>
                            <div className="db-box max-w-none! p-3!">
                                <p className="text-xs text-(--tars-faint)">Tars</p>
                                <p className="font-semibold">Reminder</p>
                                <p>Errands</p>
                            </div>
                        </>
                    )}
                </div>
            </div>
        </div>
    );
}
