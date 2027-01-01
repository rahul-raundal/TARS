"use client";

import type {ReactNode} from "react";

import type {Day} from "@/database/dates";
import type {CalendarName, PlanEvent} from "./events";

import {
    Calendar,
    ChevronLeft,
    ChevronRight,
    MapPin,
    PencilToSquare,
    Persons,
    Video,
    Xmark,
} from "@gravity-ui/icons";
import {useState} from "react";

import {addDays, addMonths, isWeekend, monday, showDay, weeksOfMonth} from "@/database/dates";
import {DemoButton} from "@/demos/demo-button";
import {TODAY} from "@/notes/sample";
import {cn} from "@/utils/cn";

import {CALENDARS, eventsBetween, showHour} from "./events";

const SPANS = ["Month", "Week"] as const;
/** How many events a day of the month has room for. */
const ROOM = 2;
const FIRST_HOUR = 9;
const LAST_HOUR = 21;
const HOUR = 26;

const tintOf = (calendar: CalendarName) =>
    `var(--tint-${CALENDARS.find(({name}) => name === calendar)?.colour ?? "grey"})`;

interface EventButtonProps {
    event: PlanEvent;
    isOpen: boolean;
    onOpen: (event: PlanEvent) => void;
}

function EventButton({event, isOpen, onOpen}: EventButtonProps) {
    const {calendar, hours, isTentative, title} = event;

    return (
        <button
            aria-expanded={isOpen}
            className={cn(
                "block h-full w-full cursor-pointer truncate rounded border-s-3 px-1 text-start text-[11px] leading-[18px] hover:brightness-95",
                isTentative && "opacity-65",
            )}
            style={{
                background: `color-mix(in oklab, ${tintOf(calendar)} 24%, transparent)`,
                borderColor: tintOf(calendar),
            }}
            title={title}
            type="button"
            onClick={() => onOpen(event)}
        >
            {hours ? (
                <span className="text-(--tars-faint) @max-xl:hidden">{showHour(hours[0])} </span>
            ) : null}
            {title}
        </button>
    );
}

/** The calendar page of Tars, with events that were made up. */
export function CalendarsDemo() {
    const [span, setSpan] = useState<(typeof SPANS)[number]>("Month");
    const [around, setAround] = useState<Day>(TODAY);
    const [hidden, setHidden] = useState<ReadonlySet<CalendarName>>(new Set());
    const [isPicking, setIsPicking] = useState(false);
    const [opened, setOpened] = useState<PlanEvent>();
    const [fullDay, setFullDay] = useState<Day>();
    const [notes, setNotes] = useState<ReadonlySet<string>>(new Set());
    const [note, setNote] = useState<PlanEvent>();

    const isMonth = span === "Month";
    const weeks = isMonth ? weeksOfMonth(around) : [monday(around)];
    const [first = around] = weeks;
    const events = eventsBetween(first, addDays(weeks.at(-1) ?? first, 6)).filter(
        ({calendar}) => !hidden.has(calendar),
    );
    const eventsOn = (day: Day) => events.filter((event) => event.day === day);
    const close = () => {
        setOpened(undefined);
        setFullDay(undefined);
        setNote(undefined);
    };
    const move = (step: -1 | 1) => {
        setAround(isMonth ? addMonths(around, step) : addDays(around, 7 * step));
        close();
    };
    const open = (event: PlanEvent) => {
        close();
        if (opened?.id !== event.id) setOpened(event);
    };
    const show = (span: (typeof SPANS)[number]) => {
        setSpan(span);
        close();
    };
    const keys: Record<string, () => void> = {
        ArrowLeft: () => move(-1),
        ArrowRight: () => move(1),
        Escape: close,
        m: () => show("Month"),
        t: () => setAround(TODAY),
        w: () => show("Week"),
    };

    return (
        <div
            className="tars-paper @container p-3! text-[13px] outline-none"
            role="group"
            tabIndex={-1}
            onKeyDown={(event) => {
                const run = keys[event.key];

                if (!run || event.ctrlKey || event.metaKey || event.altKey) return;
                event.preventDefault();
                // The event that was clicked may be gone, and the keys have to go on.
                event.currentTarget.focus({preventScroll: true});
                run();
            }}
        >
            <div className="flex flex-wrap items-center gap-1 pb-2">
                <p className="tars-heading me-auto text-lg">
                    {isMonth ? showDay(around, "month") : `Week of ${showDay(first)}`}
                </p>
                {SPANS.map((name) => (
                    <DemoButton key={name} aria-pressed={name === span} onClick={() => show(name)}>
                        {name}
                    </DemoButton>
                ))}
                <DemoButton aria-label="Earlier" title="Earlier" onClick={() => move(-1)}>
                    <ChevronLeft />
                </DemoButton>
                <DemoButton onClick={() => setAround(TODAY)}>Today</DemoButton>
                <DemoButton aria-label="Later" title="Later" onClick={() => move(1)}>
                    <ChevronRight />
                </DemoButton>
                <DemoButton aria-expanded={isPicking} onClick={() => setIsPicking(!isPicking)}>
                    <Calendar aria-hidden /> Calendars
                </DemoButton>
            </div>
            {isPicking ? (
                <div
                    aria-label="Shown calendars"
                    className="flex flex-wrap gap-3 pb-2"
                    role="group"
                >
                    {CALENDARS.map(({name}) => (
                        <label key={name} className="flex cursor-pointer items-center gap-1.5">
                            <input
                                checked={!hidden.has(name)}
                                className="size-4 cursor-pointer"
                                style={{accentColor: tintOf(name)}}
                                type="checkbox"
                                onChange={() =>
                                    setHidden(hidden.symmetricDifference(new Set([name])))
                                }
                            />
                            {name}
                        </label>
                    ))}
                </div>
            ) : null}
            <div
                className={cn(
                    "grid grid-cols-[repeat(7,minmax(0,1fr))] border-s border-t border-(--tars-line)",
                    !isMonth && "ms-9",
                )}
            >
                {Array.from({length: 7}, (_, index) => addDays(first, index)).map((day) => (
                    <p
                        key={day}
                        className="truncate border-e border-b border-(--tars-line) px-1 text-center text-xs leading-6 text-(--tars-faint)"
                    >
                        {showDay(day, "weekday")}
                        {isMonth ? "" : ` ${Number(day.slice(8))}`}
                    </p>
                ))}
                {isMonth
                    ? weeks.flatMap((week) =>
                          Array.from({length: 7}, (_, index) => addDays(week, index)).map((day) => {
                              const events = eventsOn(day);
                              const shown = events.length > ROOM ? ROOM - 1 : ROOM;

                              return (
                                  <div
                                      key={day}
                                      className={cn(
                                          "h-[76px] min-w-0 space-y-0.5 border-e border-b border-(--tars-line) p-0.5",
                                          isWeekend(day) && "db-weekend",
                                      )}
                                  >
                                      <p
                                          className={cn(
                                              "ms-auto grid size-5 place-content-center rounded-full text-[11px]",
                                              day.slice(0, 7) !== around.slice(0, 7) &&
                                                  "text-(--tars-faint)",
                                              day === TODAY &&
                                                  "bg-(--tars-button) text-(--tars-on-button)",
                                          )}
                                      >
                                          {Number(day.slice(8))}
                                      </p>
                                      {events.slice(0, shown).map((event) => (
                                          <div key={event.id} className="h-[18px]">
                                              <EventButton
                                                  event={event}
                                                  isOpen={opened?.id === event.id}
                                                  onOpen={open}
                                              />
                                          </div>
                                      ))}
                                      {events.length > shown ? (
                                          <button
                                              className="block w-full cursor-pointer truncate rounded px-1 text-start text-[11px] text-(--tars-faint) hover:bg-(--tars-hover)"
                                              type="button"
                                              onClick={() => {
                                                  close();
                                                  setFullDay(day);
                                              }}
                                          >
                                              {events.length - shown} more
                                          </button>
                                      ) : null}
                                  </div>
                              );
                          }),
                      )
                    : Array.from({length: 7}, (_, index) => addDays(first, index)).map((day) => (
                          <div
                              key={day}
                              className={cn(
                                  "relative border-e border-b border-(--tars-line)",
                                  isWeekend(day) && "db-weekend",
                              )}
                              style={{height: (LAST_HOUR - FIRST_HOUR + 1) * HOUR}}
                          >
                              {Array.from({length: LAST_HOUR - FIRST_HOUR}, (_, index) => (
                                  <div
                                      key={index}
                                      className="absolute inset-x-0 border-t border-(--tars-line) opacity-60"
                                      style={{top: (index + 1) * HOUR}}
                                  >
                                      {day === first ? (
                                          <span className="absolute -start-9 -top-2 text-[11px] text-(--tars-faint)">
                                              {showHour(FIRST_HOUR + index)}
                                          </span>
                                      ) : null}
                                  </div>
                              ))}
                              {eventsOn(day).map((event) => {
                                  const [start, end] = event.hours ?? [FIRST_HOUR - 1, FIRST_HOUR];

                                  return (
                                      <div
                                          key={event.id}
                                          className="absolute inset-x-0.5"
                                          style={{
                                              height: Math.max(18, (end - start) * HOUR - 2),
                                              top: (start - FIRST_HOUR + 1) * HOUR + 1,
                                          }}
                                      >
                                          <EventButton
                                              event={event}
                                              isOpen={opened?.id === event.id}
                                              onOpen={open}
                                          />
                                      </div>
                                  );
                              })}
                          </div>
                      ))}
            </div>
            <div aria-live="polite" className="min-h-44 pt-3">
                {opened ? (
                    <Details
                        event={opened}
                        hasNote={notes.has(opened.id)}
                        onClose={close}
                        onNote={() => {
                            setNotes(new Set([...notes, opened.id]));
                            close();
                            setNote(opened);
                        }}
                    />
                ) : null}
                {fullDay === undefined ? null : (
                    <Box label={showDay(fullDay)} onClose={close}>
                        {eventsOn(fullDay).map((event) => (
                            <div key={event.id} className="h-5">
                                <EventButton event={event} isOpen={false} onOpen={open} />
                            </div>
                        ))}
                    </Box>
                )}
                {note ? <EventNote event={note} onClose={close} /> : null}
                {opened || note || fullDay !== undefined ? null : (
                    <p className="pt-8 text-center text-(--tars-faint)">Click an event.</p>
                )}
            </div>
        </div>
    );
}

interface BoxProps {
    children: ReactNode;
    label: string;
    onClose: () => void;
}

function Box({children, label, onClose}: BoxProps) {
    return (
        <div
            aria-label={label}
            className="db-box mx-auto flex max-w-sm! flex-col gap-1.5 p-3!"
            role="group"
        >
            <div className="flex items-start gap-2">
                <p className="flex-1 text-sm font-semibold">{label}</p>
                <DemoButton aria-label="Close" className="-m-1" onClick={onClose}>
                    <Xmark />
                </DemoButton>
            </div>
            {children}
        </div>
    );
}

const showTime = ({day, hours}: PlanEvent) =>
    `${showDay(day, "longWeekday")}, ${showDay(day)}${
        hours ? `, ${showHour(hours[0])} – ${showHour(hours[1])}` : ""
    }`;

interface DetailsProps {
    event: PlanEvent;
    hasNote: boolean;
    onClose: () => void;
    onNote: () => void;
}

function Details({event, hasNote, onClose, onNote}: DetailsProps) {
    const {calendar, hasMeeting, isTentative, people, place, title} = event;
    const [hasJoined, setHasJoined] = useState(false);
    const facts = [
        {Icon: MapPin, text: place},
        {Icon: Persons, text: people?.join(", ")},
        {Icon: Calendar, text: calendar},
    ];

    return (
        <Box label={title} onClose={onClose}>
            <p className="text-(--tars-faint)">{showTime(event)}</p>
            {isTentative ? <p className="text-(--tars-faint)">Not confirmed yet</p> : null}
            {facts.map(({Icon, text}, index) =>
                text === undefined ? null : (
                    <p key={index} className="flex items-center gap-2">
                        <Icon aria-hidden className="size-3.5 text-(--tars-faint)" /> {text}
                    </p>
                ),
            )}
            {hasJoined ? (
                <p className="text-(--tars-faint)">In Tars, this opens the video call.</p>
            ) : null}
            <div className="flex justify-end gap-1 pt-1">
                {hasMeeting ? (
                    <DemoButton onClick={() => setHasJoined(true)}>
                        <Video aria-hidden /> Join
                    </DemoButton>
                ) : null}
                <DemoButton
                    className="bg-(--tars-button) text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85"
                    onClick={onNote}
                >
                    <PencilToSquare aria-hidden /> {hasNote ? "Open Note" : "New Note"}
                </DemoButton>
            </div>
        </Box>
    );
}

/** What a note about an event starts with. */
function EventNote({event, onClose}: {event: PlanEvent; onClose: () => void}) {
    const {day, hasMeeting, hours, people, place, title} = event;

    return (
        <Box label={title} onClose={onClose}>
            <p>
                <span className="rounded bg-(--tars-fill) px-1">
                    {showDay(day)}
                    {hours ? ` ${showHour(hours[0])}` : ""}
                </span>
                {hours ? ` – ${showHour(hours[1])}` : ""}
                {place === undefined ? "" : ` · ${place}`}
            </p>
            {people ? <p>With {people.join(", ")}</p> : null}
            {hasMeeting ? <p className="underline underline-offset-4">Join the meeting</p> : null}
            <p className="text-(--tars-faint)">The cursor is here, ready for your text.</p>
        </Box>
    );
}
