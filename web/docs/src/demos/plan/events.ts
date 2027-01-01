import type {Day} from "@/database/dates";

import {addDays, weekday} from "@/database/dates";

export const CALENDARS = [
    {colour: "blue", name: "Work"},
    {colour: "green", name: "Home"},
    {colour: "red", name: "Holidays"},
] as const;

export type CalendarName = (typeof CALENDARS)[number]["name"];

export interface PlanEvent {
    readonly calendar: CalendarName;
    readonly day: Day;
    /** In hours, such as 9.5. Empty if it takes the whole day. */
    readonly hours?: readonly [start: number, end: number];
    readonly id: string;
    readonly isTentative?: boolean;
    readonly hasMeeting?: boolean;
    readonly people?: readonly string[];
    readonly place?: string;
    readonly title: string;
}

const ONCE: readonly Omit<PlanEvent, "id">[] = [
    {calendar: "Holidays", day: "2027-01-01", title: "New Year’s Day"},
    {calendar: "Home", day: "2027-01-02", hours: [11, 12.5], place: "Market hall", title: "Lunch"},
    {
        calendar: "Work",
        day: "2027-01-05",
        hasMeeting: true,
        hours: [14, 15],
        people: ["Ana", "Tom"],
        title: "Start page",
    },
    {
        calendar: "Work",
        day: "2027-01-07",
        hours: [13, 14.5],
        people: ["Mia"],
        place: "Room 2",
        title: "Interview",
    },
    {calendar: "Home", day: "2027-01-07", hours: [17, 18], title: "Dentist"},
    {
        calendar: "Home",
        day: "2027-01-12",
        hours: [18, 20],
        isTentative: true,
        people: ["Sam"],
        title: "Cooking",
    },
    {calendar: "Home", day: "2027-01-16", title: "Trip to the coast"},
    {
        calendar: "Work",
        day: "2027-01-20",
        hasMeeting: true,
        hours: [10, 11.5],
        people: ["Ana", "Mia", "Tom"],
        title: "Plan for spring",
    },
];

/** Every event from one day to another, with those that repeat. */
export function eventsBetween(first: Day, last: Day): PlanEvent[] {
    const events: PlanEvent[] = [];

    for (let day = first; day <= last; day = addDays(day, 1)) {
        // The first of January is a holiday, so the weekly meeting starts after it.
        if (weekday(day) === 0 && day > "2027-01-01") {
            events.push({
                calendar: "Work",
                day,
                hasMeeting: true,
                hours: [9.5, 10],
                id: `weekly ${day}`,
                people: ["Ana", "Mia", "Tom"],
                title: "Weekly meeting",
            });
        }
        if (weekday(day) === 3) {
            events.push({
                calendar: "Home",
                day,
                hours: [19, 20.5],
                id: `choir ${day}`,
                place: "Town hall",
                title: "Choir",
            });
        }
    }

    return [
        ...events,
        ...ONCE.filter(({day}) => first <= day && day <= last).map((event) => ({
            ...event,
            id: `${event.title} ${event.day}`,
        })),
    ].toSorted((a, b) => a.day.localeCompare(b.day, "en") || startOf(a) - startOf(b));
}

const startOf = ({hours}: PlanEvent) => hours?.[0] ?? -1;

/** `09:30` for 9.5. */
export const showHour = (hour: number): string =>
    `${String(Math.floor(hour)).padStart(2, "0")}:${String((hour % 1) * 60).padStart(2, "0")}`;
