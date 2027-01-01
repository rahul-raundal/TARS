"use client";

import {ArrowUturnCcwLeft} from "@gravity-ui/icons";
import {useState} from "react";

import {DemoButton} from "@/demos/demo-button";

type Piece = string | {readonly to: string};

interface Linked {
    readonly id: string;
    readonly lines: readonly (readonly Piece[])[];
    readonly title: string;
}

const START: readonly Linked[] = [
    {
        id: "trip",
        lines: [["Four days, one backpack. Everything to bring is in ", {to: "packing"}, "."]],
        title: "Trip plan",
    },
    {id: "packing", lines: [["Passport, charger and a rain jacket."]], title: "Packing list"},
    {
        id: "soup",
        lines: [["The best one was at the market, on the ", {to: "trip"}, "."]],
        title: "Tomato soup",
    },
];

/** What was typed after `[[`, `@` or `>>`. */
const QUERY = /(?:\[\[|(?:^|\s)@|>>)([^[\]@>]*)$/;

/** Notes that link to each other. More links can be typed. */
export function LinksDemo() {
    const [notes, setNotes] = useState(START);
    const [shown, setShown] = useState("trip");
    const [line, setLine] = useState("");
    const [picked, setPicked] = useState(0);
    const [isListOpen, setIsListOpen] = useState(false);
    const note = notes.find(({id}) => id === shown) ?? START[0];

    if (!note) return null;

    const typed = QUERY.exec(line);
    const wanted = (typed?.[1] ?? "").trim();
    const choices = typed
        ? [
              ...notes
                  .filter(
                      ({id, title}) =>
                          id !== shown && title.toLowerCase().includes(wanted.toLowerCase()),
                  )
                  .map(({id, title}) => ({id, label: title})),
              ...(wanted === "" ||
              notes.some(({title}) => title.toLowerCase() === wanted.toLowerCase())
                  ? []
                  : [{id: undefined, label: `New page “${wanted}”`}]),
          ]
        : [];
    const backlinks = notes.filter(
        ({id, lines}) =>
            id !== shown &&
            lines.flat().some((piece) => typeof piece !== "string" && piece.to === shown),
    );
    const titleOf = (to: string) => notes.find(({id}) => id === to)?.title || "New Note";
    const open = (id: string) => {
        setShown(id);
        setLine("");
        setIsListOpen(false);
    };
    const add = (index: number) => {
        const choice = choices[index];

        if (!choice || !typed) return;
        const before = line.slice(0, typed.index + (/^\s/.test(typed[0]) ? 1 : 0));
        const id = choice.id ?? crypto.randomUUID();

        setNotes([
            ...notes.map((other) =>
                other.id === shown
                    ? {...other, lines: [...other.lines, [before, {to: id}]]}
                    : other,
            ),
            ...(choice.id === undefined ? [{id, lines: [], title: wanted}] : []),
        ]);
        setLine("");
        setPicked(0);
    };

    return (
        <div className="tars-paper text-[15px]">
            <input
                aria-label="Title"
                className="tars-heading w-full bg-transparent text-2xl text-(--tars-ink) outline-none"
                maxLength={40}
                value={note.title}
                onChange={({target}) =>
                    setNotes(
                        notes.map((other) =>
                            other.id === shown ? {...other, title: target.value} : other,
                        ),
                    )
                }
            />
            {backlinks.length > 0 ? (
                <DemoButton
                    aria-expanded={isListOpen}
                    className="-ms-2 text-xs text-(--tars-faint)"
                    onClick={() => setIsListOpen(!isListOpen)}
                >
                    <ArrowUturnCcwLeft aria-hidden />
                    {backlinks.length === 1 ? "1 backlink" : `${backlinks.length} backlinks`}
                </DemoButton>
            ) : (
                <div className="h-7" />
            )}
            {isListOpen && backlinks.length > 0 ? (
                <div className="mb-2 rounded-(--tars-radius) bg-(--tars-fill) p-1">
                    {backlinks.map(({id}) => (
                        <DemoButton
                            key={id}
                            className="w-full justify-start"
                            onClick={() => open(id)}
                        >
                            {titleOf(id)}
                        </DemoButton>
                    ))}
                </div>
            ) : null}
            {note.lines.map((pieces, index) => (
                <p key={index} className="py-1 leading-6">
                    {pieces.map((piece, index) =>
                        typeof piece === "string" ? (
                            piece
                        ) : (
                            <button
                                key={index}
                                className="cursor-pointer rounded px-0.5 font-medium underline decoration-(--tars-faint) underline-offset-4 hover:bg-(--tars-hover)"
                                type="button"
                                onClick={() => open(piece.to)}
                            >
                                {titleOf(piece.to)}
                            </button>
                        ),
                    )}
                </p>
            ))}
            <div className="relative">
                <input
                    aria-label="A new line of the note"
                    className="w-full bg-transparent py-1 leading-6 text-(--tars-ink) outline-none placeholder:text-(--tars-faint)"
                    maxLength={80}
                    placeholder="Type [[ to link to a note"
                    spellCheck={false}
                    value={line}
                    onChange={({target}) => {
                        setLine(target.value);
                        setPicked(0);
                    }}
                    onKeyDown={(event) => {
                        const step = {ArrowDown: 1, ArrowUp: -1}[event.key];

                        if (choices.length === 0) return;
                        if (event.key === "Enter") add(picked);
                        else if (step !== undefined) {
                            setPicked((picked + step + choices.length) % choices.length);
                        } else return;
                        event.preventDefault();
                    }}
                />
                {choices.length > 0 ? (
                    <div className="db-box absolute start-0 top-full z-10">
                        {choices.map(({id, label}, index) => (
                            <button
                                key={id ?? "new"}
                                aria-pressed={index === picked}
                                className="block w-full cursor-pointer rounded-(--tars-radius) px-2 py-1 text-start hover:bg-(--tars-hover) aria-pressed:bg-(--tars-hover)"
                                type="button"
                                onClick={() => add(index)}
                            >
                                {label}
                            </button>
                        ))}
                    </div>
                ) : null}
            </div>
            <div className="h-28" />
        </div>
    );
}
