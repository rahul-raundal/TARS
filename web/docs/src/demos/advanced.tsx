"use client";

import {ArrowsRotateLeft, Magnifier, SquareCheck} from "@gravity-ui/icons";
import {useState} from "react";

import {StaticBlocks} from "@/editor/block-row";
import {makeBlocks} from "@/editor/blocks";

import {DemoButton} from "./demo-button";
import {findTags, readDate} from "./read-text";

const NOTES = ["Trip plan", "Shopping"];

export function SyncedDemo() {
    const [text, setText] = useState("Meet at platform 4 at 7:40.");

    return (
        <div className="grid gap-4 sm:grid-cols-2">
            {NOTES.map((note) => (
                <div
                    key={note}
                    className="tars-paper rounded-(--tars-radius-lg) border border-(--tars-line) bg-(--tars-pane) p-4"
                >
                    <p className="tars-heading pb-3 text-lg">{note}</p>
                    <div className="rounded-md p-2 ring-1 ring-(--tars-mark)">
                        <p className="flex items-center gap-1.5 pb-1 text-[11px] text-(--tars-faint)">
                            <ArrowsRotateLeft className="size-3" /> Synced with 1 other place
                        </p>
                        <textarea
                            aria-label={`Synced text in ${note}`}
                            className="block w-full resize-none bg-transparent text-sm text-(--tars-ink) outline-none"
                            rows={3}
                            value={text}
                            onChange={({target}) => setText(target.value)}
                        />
                    </div>
                </div>
            ))}
        </div>
    );
}

const MORNING = ["Water the plants", "Plan the day", "Walk"];

export function ButtonDemo() {
    const [days, setDays] = useState(0);

    return (
        <div className="tars-paper flex flex-col gap-3">
            <DemoButton
                className="self-start border border-(--tars-line) bg-(--tars-popover) px-3"
                onClick={() => setDays(Math.min(days + 1, 4))}
            >
                <SquareCheck /> New morning
            </DemoButton>
            <div aria-live="polite">
                {Array.from({length: days}, (_, day) => (
                    <StaticBlocks
                        key={day}
                        blocks={makeBlocks(
                            {kind: "h3", text: `Morning ${days - day}`},
                            ...MORNING.map((text) => ({kind: "todo" as const, text})),
                        )}
                    />
                ))}
                {days === 0 ? (
                    <p className="text-sm text-(--tars-faint)">
                        Each click adds a heading and three to-dos.
                    </p>
                ) : null}
            </div>
        </div>
    );
}

const DATES = ["tomorrow", "friday", "next week", "in 3 days"];

export function DatesDemo() {
    const [typed, setTyped] = useState("tomorrow");
    // Read in the browser after a click or key, as the server may have another day.
    const [today, setToday] = useState<Date>();
    const date = today && readDate(typed, today);

    const type = (text: string) => {
        setTyped(text);
        setToday(new Date());
    };

    return (
        <div className="tars-paper flex flex-col gap-4">
            <p className="flex flex-wrap items-center gap-x-1.5 text-lg">
                Call Sam
                <span className="flex items-center rounded bg-(--tars-fill) ps-1.5">
                    @
                    <input
                        aria-label="Date in words"
                        className="w-32 bg-transparent text-(--tars-ink) outline-none"
                        spellCheck={false}
                        value={typed}
                        onChange={({target}) => type(target.value)}
                        onFocus={() => setToday(new Date())}
                    />
                </span>
            </p>
            <div className="flex flex-wrap gap-1">
                {DATES.map((words) => (
                    <DemoButton
                        key={words}
                        aria-pressed={words === typed}
                        onClick={() => type(words)}
                    >
                        {words}
                    </DemoButton>
                ))}
            </div>
            <p className="min-h-6 text-sm text-(--tars-faint)" role="status">
                {date
                    ? date.toLocaleDateString("en-GB", {
                          day: "numeric",
                          month: "long",
                          weekday: "long",
                          year: "numeric",
                      })
                    : today
                      ? "Not a date yet"
                      : "Click a date to read it"}
            </p>
        </div>
    );
}

export function TagsDemo() {
    const [text, setText] = useState("Book the ferry #trip and ask Sam #call");
    const pieces = findTags(text);
    const tags = pieces.filter(({isTag}) => isTag).map(({text}) => text);
    const different = tags.filter(
        (tag, index) =>
            tags.findIndex((other) => other.toLowerCase() === tag.toLowerCase()) === index,
    );

    return (
        <div className="tars-paper flex flex-col gap-4">
            <div className="grid rounded-(--tars-radius) bg-(--tars-fill) p-3 text-[15px] leading-6">
                <p
                    aria-hidden
                    className="col-start-1 row-start-1 min-h-12 wrap-anywhere whitespace-pre-wrap"
                >
                    {pieces.map(({isTag, text}, index) => (
                        <span
                            key={index}
                            className={
                                isTag
                                    ? "rounded bg-(--tars-selected) shadow-[0_0_0_2px_var(--tars-selected)]"
                                    : undefined
                            }
                        >
                            {text}
                        </span>
                    ))}
                </p>
                <textarea
                    aria-label="Text with tags"
                    className="col-start-1 row-start-1 min-h-12 resize-none overflow-hidden bg-transparent wrap-anywhere whitespace-pre-wrap text-transparent caret-(--tars-ink) outline-none"
                    maxLength={120}
                    spellCheck={false}
                    value={text}
                    onChange={({target}) => setText(target.value)}
                />
            </div>
            <div>
                <p className="pb-1.5 text-xs font-semibold text-(--tars-faint)">
                    Tags in the sidebar
                </p>
                <div className="flex min-h-7 flex-wrap gap-1.5 text-[13px]">
                    {different.map((tag) => (
                        <span key={tag} className="rounded-full bg-(--tars-fill) px-2.5 py-0.5">
                            {tag}
                        </span>
                    ))}
                </div>
            </div>
        </div>
    );
}

const EMOJI = [
    ["😀", "grinning happy smile"],
    ["😂", "joy laugh tears"],
    ["😍", "love heart eyes"],
    ["🤔", "thinking hmm"],
    ["🎉", "tada party"],
    ["🚀", "rocket launch"],
    ["🔥", "fire hot"],
    ["💡", "bulb idea light"],
    ["✅", "check done yes"],
    ["❌", "cross no"],
    ["⭐", "star"],
    ["❤️", "heart love red"],
    ["👍", "thumbs up yes"],
    ["👏", "clap"],
    ["🙏", "pray thanks"],
    ["👀", "eyes look"],
    ["🌱", "seedling plant"],
    ["🌊", "wave sea"],
    ["☀️", "sun sunny"],
    ["🌙", "moon night"],
    ["☕", "coffee"],
    ["🍕", "pizza"],
    ["🍎", "apple"],
    ["📚", "books read"],
    ["📌", "pin"],
    ["📅", "calendar date"],
    ["✈️", "plane airplane travel"],
    ["🚲", "bike bicycle"],
    ["🏠", "house home"],
    ["🎵", "music note"],
    ["🐱", "cat"],
    ["🐶", "dog"],
] as const;

export function EmojiDemo() {
    const [typed, setTyped] = useState("");
    const [picked, setPicked] = useState("☕");
    const query = typed.replace(/^:/, "").trim().toLowerCase();
    const found = EMOJI.filter(([, words]) =>
        words.split(" ").some((word) => word.startsWith(query)),
    );

    return (
        <div className="tars-paper flex flex-col items-center gap-4">
            <p className="text-lg">Breakfast at the harbour {picked}</p>
            <div className="w-full max-w-[300px] rounded-lg border border-(--tars-line) bg-(--tars-popover) p-2 shadow-lg">
                <label className="flex items-center gap-2 border-b border-(--tars-line) px-1.5 pb-2 text-sm">
                    <Magnifier className="size-3.5 text-(--tars-faint)" />
                    <input
                        aria-label="Find an emoji"
                        className="w-full bg-transparent text-(--tars-ink) outline-none placeholder:text-(--tars-faint)"
                        placeholder="Try rocket or heart"
                        value={typed}
                        onChange={({target}) => setTyped(target.value)}
                    />
                </label>
                <div className="grid h-32 grid-cols-8 content-start pt-2">
                    {found.map(([emoji, words]) => (
                        <DemoButton
                            key={emoji}
                            aria-label={words.split(" ")[0]}
                            className="h-8 min-w-0 px-0 text-lg"
                            onClick={() => setPicked(emoji)}
                        >
                            {emoji}
                        </DemoButton>
                    ))}
                </div>
            </div>
        </div>
    );
}
