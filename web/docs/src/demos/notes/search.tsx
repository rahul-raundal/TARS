"use client";

import type {Having, Piece, Query} from "@/notes/search";

import {ChevronDown, ChevronUp, Magnifier, Paperclip, Xmark} from "@gravity-ui/icons";
import {useState} from "react";

import {showDay} from "@/database/dates";
import {Pick} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {RANGES, daysOf, showEdited, sortNotes} from "@/notes/organise";
import {Heading} from "@/notes/rows";
import {FOLDERS, NOTES, TODAY} from "@/notes/sample";
import {HAVING, SEARCH_ORDERS, findNotes, markFound, readSearch} from "@/notes/search";
import {cn} from "@/utils/cn";

const TIMES = ["Any time", ...RANGES] as const;
const PLACES = [
    {id: "all", name: "All notes"},
    {id: "notes", name: "Notes"},
    ...FOLDERS.map(({id, name}) => ({id, name})),
];

function Found({pieces}: {pieces: readonly Piece[]}) {
    return pieces.map(({isFound, text}, index) =>
        isFound ? (
            <mark key={index} className="rounded-xs bg-(--tars-selected) text-(--tars-ink)">
                {text}
            </mark>
        ) : (
            text
        ),
    );
}

/** What was understood of a search, such as `Created 21 Dec 2026 – 27 Dec 2026`. */
function describe({created, edited, having}: NonNullable<ReturnType<typeof readSearch>>): string {
    const times = Object.entries({Created: created, Edited: edited}).flatMap(([verb, days]) => {
        if (!days) return [];
        const [first, last] = [days.first, days.last].map((day) => day && showDay(day, "medium"));

        if (first === undefined) return [`${verb} until ${last}`];
        if (last === undefined) return [`${verb} since ${first}`];

        return [`${verb} ${first === last ? first : `${first} – ${last}`}`];
    });

    return [...times, ...(having ? [HAVING[having]] : [])].join(", ");
}

/** The search of Tars, over the notes of the examples. */
export function SearchDemo() {
    const [text, setText] = useState("");
    const [isLiteral, setIsLiteral] = useState(false);
    const [having, setHaving] = useState<Having>();
    const [order, setOrder] = useState<Query["order"]>("Best match");
    const [isTitleOnly, setIsTitleOnly] = useState(false);
    const [place, setPlace] = useState("all");
    const [created, setCreated] = useState<(typeof TIMES)[number]>("Any time");
    const [edited, setEdited] = useState<(typeof TIMES)[number]>("Any time");
    const [picked, setPicked] = useState(0);
    const [opened, setOpened] = useState<string>();

    const words = isLiteral ? undefined : readSearch(text, TODAY);
    const rangeOf = (time: (typeof TIMES)[number]) => {
        if (time === "Any time") return undefined;
        const [first, last] = daysOf(time, TODAY);

        return {first, last};
    };
    const isFiltered =
        having !== undefined ||
        isTitleOnly ||
        place !== "all" ||
        created !== "Any time" ||
        edited !== "Any time";
    const isEmpty = text.trim() === "" && !isFiltered;
    const hits = isEmpty
        ? sortNotes(NOTES, "Date Edited")
              .slice(0, 3)
              .map((note) => ({file: undefined, note, pieces: markFound(note.text, "")}))
        : findNotes(NOTES, {
              created: words?.created ?? rangeOf(created),
              edited: words?.edited ?? rangeOf(edited),
              folder: place === "all" ? undefined : place,
              having: having ?? words?.having,
              isTitleOnly,
              order,
              text: words?.text ?? text,
          });
    const change = (run: () => void) => {
        run();
        setPicked(0);
    };
    const open = (index: number) => {
        const hit = hits[index];

        if (hit) setOpened(hit.note.title);
    };
    const chip =
        "inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-full bg-(--tars-selected) px-2.5 text-xs [&_svg]:size-3";

    return (
        <div className="tars-paper text-[13px]">
            <div className="flex items-center gap-2 border-b border-(--tars-line) pb-2">
                <Magnifier aria-hidden className="size-4 shrink-0 text-(--tars-faint)" />
                <input
                    aria-label="Search all notes"
                    className="min-w-0 flex-1 bg-transparent text-base text-(--tars-ink) outline-none placeholder:text-(--tars-faint)"
                    maxLength={80}
                    placeholder="Search all notes"
                    spellCheck={false}
                    value={text}
                    onChange={({target}) =>
                        change(() => {
                            setText(target.value);
                            setIsLiteral(false);
                        })
                    }
                    onKeyDown={(event) => {
                        const step = {ArrowDown: 1, ArrowUp: -1}[event.key];

                        if (event.key === "Enter") open(picked);
                        else if (step !== undefined) {
                            setPicked(Math.max(0, Math.min(hits.length - 1, picked + step)));
                        } else return;
                        event.preventDefault();
                    }}
                />
            </div>
            <div className="flex flex-wrap items-center gap-1.5 py-2">
                {words ? (
                    <button
                        className={chip}
                        title="Search for the typed words instead"
                        type="button"
                        onClick={() => setIsLiteral(true)}
                    >
                        {describe(words)} <Xmark aria-hidden />
                    </button>
                ) : null}
                {having ? (
                    <button
                        className={chip}
                        title="Remove"
                        type="button"
                        onClick={() => change(() => setHaving(undefined))}
                    >
                        {HAVING[having]} <Xmark aria-hidden />
                    </button>
                ) : null}
                <Pick
                    label="Sort"
                    names={SEARCH_ORDERS.map((id) => ({id, name: `Sort: ${id}`}))}
                    picked={order}
                    onPick={setOrder}
                />
                <DemoButton
                    aria-pressed={isTitleOnly}
                    onClick={() => change(() => setIsTitleOnly(!isTitleOnly))}
                >
                    Title only
                </DemoButton>
                <Pick
                    label="In"
                    names={PLACES.map(({id, name}) => ({id, name: `In: ${name}`}))}
                    picked={place}
                    onPick={(place) => change(() => setPlace(place))}
                />
                <Pick
                    label="Created"
                    names={TIMES.map((id) => ({id, name: `Created: ${id}`}))}
                    picked={created}
                    onPick={(time) => change(() => setCreated(time))}
                />
                <Pick
                    label="Edited"
                    names={TIMES.map((id) => ({id, name: `Edited: ${id}`}))}
                    picked={edited}
                    onPick={(time) => change(() => setEdited(time))}
                />
            </div>
            <div className="h-72 overflow-y-auto">
                {isEmpty ? (
                    <>
                        <Heading>Suggested searches</Heading>
                        {(Object.keys(HAVING) as Having[]).map((having) => (
                            <button
                                key={having}
                                className="block w-full cursor-pointer rounded-(--tars-radius) px-2.5 py-1 text-start hover:bg-(--tars-hover)"
                                type="button"
                                onClick={() => change(() => setHaving(having))}
                            >
                                {HAVING[having]}
                            </button>
                        ))}
                    </>
                ) : null}
                {hits.length > 0 ? <Heading>{isEmpty ? "Recent" : "Notes"}</Heading> : null}
                {hits.map(({file, note, pieces}, index) => (
                    <button
                        key={note.id}
                        aria-pressed={index === picked}
                        className="block w-full cursor-pointer rounded-(--tars-radius) px-2.5 py-1.5 text-start leading-[18px] aria-pressed:bg-(--tars-hover)"
                        type="button"
                        onClick={() => {
                            setPicked(index);
                            open(index);
                        }}
                        onPointerMove={() => setPicked(index)}
                    >
                        <span className="flex justify-between gap-3">
                            <span className="truncate font-semibold">
                                <Found pieces={markFound(note.title, words?.text ?? text)} />
                            </span>
                            <span className="shrink-0 text-xs text-(--tars-faint)">
                                {showEdited(note, TODAY)}
                            </span>
                        </span>
                        <span className="line-clamp-2 text-xs">
                            {file === undefined ? null : (
                                <span className="me-2 inline-flex items-center gap-1 text-(--tars-faint)">
                                    <Paperclip aria-hidden className="size-3" />
                                    {file}
                                </span>
                            )}
                            <Found pieces={pieces} />
                        </span>
                    </button>
                ))}
                {hits.length === 0 ? (
                    <p className="py-8 text-center text-(--tars-faint)">No notes found</p>
                ) : null}
            </div>
            <p
                aria-live="polite"
                className="min-h-7 border-t border-(--tars-line) pt-2 text-xs text-(--tars-faint)"
            >
                {opened === undefined ? "" : `In Tars, this opens “${opened}”.`}
            </p>
        </div>
    );
}

const TEXT =
    "The train leaves at 7:40, so we meet at the station at 7:15. If you miss the train, take the next one: a train leaves every hour. Bring something to eat, as the train has no café. The training for the race can wait.";

/** A note with the bar that looks for words in it. */
export function FindDemo() {
    const [text, setText] = useState("train");
    const [at, setAt] = useState(0);
    const pieces = findInside(TEXT, text);
    const count = pieces.filter(({isFound}) => isFound).length;
    const go = (step: -1 | 1) => setAt(count === 0 ? 0 : (at + step + count) % count);

    return (
        <div className="tars-paper text-[15px]">
            <div className="flex items-center gap-1 rounded-(--tars-radius) border border-(--tars-line) px-2 py-1 text-[13px]">
                <input
                    aria-label="Find in page"
                    className="min-w-0 flex-1 bg-transparent text-(--tars-ink) outline-none placeholder:text-(--tars-faint)"
                    maxLength={40}
                    placeholder="Find in page"
                    spellCheck={false}
                    value={text}
                    onChange={({target}) => {
                        setText(target.value);
                        setAt(0);
                    }}
                    onKeyDown={(event) => {
                        if (event.key !== "Enter") return;
                        event.preventDefault();
                        go(event.shiftKey ? -1 : 1);
                    }}
                />
                <span aria-live="polite" className="text-xs text-(--tars-faint)">
                    {text === "" ? "" : count === 0 ? "No results" : `${at + 1} of ${count}`}
                </span>
                <DemoButton aria-label="Previous" title="Previous" onClick={() => go(-1)}>
                    <ChevronUp />
                </DemoButton>
                <DemoButton aria-label="Next" title="Next" onClick={() => go(1)}>
                    <ChevronDown />
                </DemoButton>
            </div>
            <p className="tars-heading pt-4 text-2xl">Packing list</p>
            <p className="pt-2 leading-7">
                {pieces.map(({isFound, text}, index) => {
                    const place = pieces.slice(0, index).filter(({isFound}) => isFound).length;

                    return isFound ? (
                        <mark
                            key={index}
                            className={cn(
                                "rounded-xs bg-(--tars-selected) text-(--tars-ink)",
                                place === at && "outline-2 outline-(--tars-mark)",
                            )}
                        >
                            {text}
                        </mark>
                    ) : (
                        text
                    );
                })}
            </p>
        </div>
    );
}

/** The text in pieces. Unlike a search, this finds letters inside words too. */
function findInside(text: string, search: string): Piece[] {
    const pieces: Piece[] = [];
    const wanted = search.toLowerCase();
    let end = 0;

    while (wanted !== "") {
        const at = text.toLowerCase().indexOf(wanted, end);

        if (at < 0) break;
        pieces.push(
            {isFound: false, text: text.slice(end, at)},
            {isFound: true, text: text.slice(at, at + wanted.length)},
        );
        end = at + wanted.length;
    }

    return [...pieces, {isFound: false, text: text.slice(end)}];
}
