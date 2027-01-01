"use client";

import type {KeyboardEvent} from "react";

import {useState} from "react";

import {DemoButton} from "./demo-button";

const MARKS = [
    {className: "font-bold", keys: "Ctrl+b", label: "B", name: "Bold"},
    {className: "italic", keys: "Ctrl+i", label: "I", name: "Italic"},
    {className: "underline", keys: "Ctrl+u", label: "U", name: "Underline"},
    {className: "line-through", keys: "Ctrl+Shift+S", label: "S", name: "Strikethrough"},
    {
        className: "rounded bg-(--tars-fill) px-1 font-mono text-[0.9em]",
        keys: "Ctrl+e",
        label: "<>",
        name: "Code",
    },
] as const;

type MarkName = (typeof MARKS)[number]["name"];

export function TextStylesDemo() {
    const [on, setOn] = useState<readonly MarkName[]>(["Bold"]);
    const toggle = (name: MarkName) =>
        setOn(on.includes(name) ? on.filter((other) => other !== name) : [...on, name]);

    const pressKeys = (event: KeyboardEvent) => {
        const keys = `${event.ctrlKey ? "Ctrl+" : ""}${event.shiftKey ? "Shift+" : ""}${event.key}`;
        const mark = MARKS.find((mark) => mark.keys === keys);

        if (!mark) return;
        event.preventDefault();
        toggle(mark.name);
    };

    // `underline` and `line-through` are one property, so both need a class of their own.
    const lines = [
        on.includes("Underline") && "underline",
        on.includes("Strikethrough") && "line-through",
    ]
        .filter(Boolean)
        .join(" ");
    const classes = MARKS.filter(({name}) => on.includes(name) && !/^(Under|Strike)/.test(name));

    return (
        <div
            aria-label="Example of text styles"
            className="tars-paper flex flex-col items-center gap-5"
            role="group"
            tabIndex={0}
            onKeyDown={pressKeys}
        >
            <div className="flex items-center gap-0.5 rounded-lg border border-(--tars-line) bg-(--tars-popover) p-1 shadow-lg">
                {MARKS.map(({className, label, name}) => (
                    <DemoButton
                        key={name}
                        aria-label={name}
                        aria-pressed={on.includes(name)}
                        onClick={() => toggle(name)}
                    >
                        <span className={name === "Code" ? "font-mono" : className}>{label}</span>
                    </DemoButton>
                ))}
            </div>
            <p className="text-lg">
                The market opens{" "}
                <span
                    className={`bg-(--tars-selected) ${classes.map(({className}) => className).join(" ")}`}
                    style={{textDecorationLine: lines || undefined}}
                >
                    at nine
                </span>{" "}
                on Sunday.
            </p>
        </div>
    );
}

const COLOURS = [
    "grey",
    "brown",
    "orange",
    "yellow",
    "green",
    "blue",
    "purple",
    "pink",
    "red",
] as const;

type Colour = (typeof COLOURS)[number];

interface Picked {
    colour: Colour;
    isBackground: boolean;
}

function styleOf({colour, isBackground}: Picked) {
    const tint = `var(--tint-${colour})`;

    return isBackground
        ? {background: `color-mix(in oklab, ${tint} 24%, transparent)`}
        : {color: tint};
}

export function ColoursDemo() {
    const [picked, setPicked] = useState<Picked>({colour: "blue", isBackground: true});

    return (
        <div className="tars-paper flex flex-col items-center gap-5">
            <p className="rounded px-2 py-1 text-lg font-medium" style={styleOf(picked)}>
                Call the bike shop
            </p>
            {[false, true].map((isBackground) => (
                <div
                    key={String(isBackground)}
                    className="flex flex-wrap items-center justify-center gap-1"
                >
                    {COLOURS.map((colour) => (
                        <DemoButton
                            key={colour}
                            aria-label={`${colour} ${isBackground ? "background" : "text"}`}
                            aria-pressed={
                                colour === picked.colour && isBackground === picked.isBackground
                            }
                            className="size-8 border border-(--tars-line) font-semibold aria-pressed:bg-transparent aria-pressed:ring-2 aria-pressed:ring-(--tars-ink)"
                            style={styleOf({colour, isBackground})}
                            title={colour}
                            onClick={() => setPicked({colour, isBackground})}
                        >
                            A
                        </DemoButton>
                    ))}
                </div>
            ))}
        </div>
    );
}
