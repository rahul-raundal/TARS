"use client";

import type {Note} from "@/notes/sample";

import {ChevronDown, FaceSmile, Lock, Picture, Plus} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {CommandMenu} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {Landscape} from "@/demos/landscape";
import {NoteRow} from "@/notes/rows";
import {TODAY} from "@/notes/sample";
import {cn} from "@/utils/cn";

const FONTS = {
    Default: "font-(family-name:--tars-font)",
    Mono: "font-mono",
    Serif: "font-serif",
} as const;

const count = (amount: number, name: string) => `${amount} ${name}${amount === 1 ? "" : "s"}`;

/** What the menu of a page can change about how it looks. */
export function PageOptionsDemo() {
    const [font, setFont] = useState<keyof typeof FONTS>("Serif");
    const [isSmall, setIsSmall] = useState(false);
    const [isWide, setIsWide] = useState(false);
    const [isLocked, setIsLocked] = useState(false);
    const [text, setText] = useState(
        "The bread is better on the second day. Cut it thick, toast it, and wait until the butter stops shining.",
    );
    const options = [
        ...(["Default", "Serif", "Mono"] as const).map((name) => ({
            isOn: name === font,
            label: name,
            run: () => setFont(name),
        })),
        {isOn: isSmall, label: "Small text", run: () => setIsSmall(!isSmall)},
        {isOn: isWide, label: "Full width", run: () => setIsWide(!isWide)},
        {isOn: isLocked, label: "Lock page", run: () => setIsLocked(!isLocked)},
    ];

    return (
        <div className="tars-paper grid gap-6 text-[13px] md:grid-cols-[1fr_180px]">
            <div className={cn("w-full", FONTS[font], !isWide && "mx-auto max-w-72")}>
                <button
                    className={cn(
                        "flex h-6 cursor-pointer items-center gap-1.5 text-xs text-(--tars-faint)",
                        isLocked || "invisible",
                    )}
                    title="Click to unlock"
                    type="button"
                    onClick={() => setIsLocked(false)}
                >
                    <Lock aria-hidden className="size-3" /> Locked
                </button>
                <p
                    className={cn(
                        "pb-2 text-3xl font-bold",
                        font === "Default" && "tars-heading",
                        isSmall && "text-2xl",
                    )}
                >
                    Bread
                </p>
                <textarea
                    aria-label="Text of the page"
                    className={cn(
                        "field-sizing-content min-h-36 w-full resize-none bg-transparent outline-none",
                        isSmall ? "text-[13px] leading-5" : "text-base leading-6",
                    )}
                    maxLength={400}
                    readOnly={isLocked}
                    spellCheck={false}
                    value={text}
                    onChange={({target}) => setText(target.value)}
                />
            </div>
            <div
                aria-label="Page options"
                className="db-box flex w-full min-w-0! flex-col self-start"
                role="group"
            >
                <p className="px-2 pb-1 text-xs text-(--tars-faint)">Font</p>
                {options.map(({isOn, label, run}) => (
                    <button
                        key={label}
                        aria-pressed={isOn}
                        className="flex cursor-pointer justify-between rounded-(--tars-radius) px-2 py-1 text-start hover:bg-(--tars-hover)"
                        type="button"
                        onClick={run}
                    >
                        {label}
                        {isOn ? <span aria-hidden>✓</span> : null}
                    </button>
                ))}
                <p className="mt-1 border-t border-(--tars-line) px-2 pt-1.5 text-xs text-(--tars-faint)">
                    {count(text.split(/\s+/).filter(Boolean).length, "word")}
                    <br />
                    {count([...text].length, "character")}
                </p>
            </div>
        </div>
    );
}

const ICONS = ["🍞", "🧳", "📚", "🌱", "🎁", "🚲"] as const;

/** Covers in the colours of the look. */
const COVERS = [
    {name: "Warm", style: "linear-gradient(120deg, var(--tint-orange), var(--tint-pink))"},
    {name: "Cool", style: "linear-gradient(120deg, var(--tint-blue), var(--tint-purple))"},
    {name: "Green", style: "linear-gradient(120deg, var(--tint-green), var(--tint-yellow))"},
] as const;

type Cover = (typeof COVERS)[number]["name"] | "Picture";

export function IconAndCoverDemo() {
    const [icon, setIcon] = useState<string | undefined>("🍞");
    const [cover, setCover] = useState<Cover | undefined>("Picture");
    const colours = COVERS.find(({name}) => name === cover);
    const button =
        "inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-(--tars-radius) px-2 text-[13px] text-(--tars-faint) hover:bg-(--tars-hover) [&_svg]:size-3.5";

    return (
        <div className="tars-paper overflow-hidden p-0!">
            {cover === undefined ? null : (
                <div
                    className="h-32"
                    style={colours ? {backgroundImage: colours.style} : undefined}
                >
                    {cover === "Picture" ? <Landscape className="size-full" /> : null}
                </div>
            )}
            <div className="p-5">
                {icon === undefined ? null : (
                    <p className={cn("text-5xl leading-none", cover !== undefined && "-mt-11")}>
                        {icon}
                    </p>
                )}
                <div className="-ms-2 flex flex-wrap gap-1 py-2">
                    <CommandMenu
                        commands={[
                            ...ICONS.map((name) => ({
                                isOn: name === icon,
                                label: name,
                                run: () => setIcon(name),
                            })),
                            {label: "Remove", run: () => setIcon(undefined)},
                        ]}
                        label="Icon"
                    >
                        <Button className={button}>
                            <FaceSmile aria-hidden />
                            {icon === undefined ? "Add icon" : "Change icon"}
                        </Button>
                    </CommandMenu>
                    <CommandMenu
                        commands={[
                            ...COVERS.map(({name}) => ({
                                isOn: name === cover,
                                label: name,
                                run: () => setCover(name),
                            })),
                            {
                                isOn: cover === "Picture",
                                label: "Picture",
                                run: () => setCover("Picture"),
                            },
                            {label: "Remove", run: () => setCover(undefined)},
                        ]}
                        label="Cover"
                    >
                        <Button className={button}>
                            <Picture aria-hidden />
                            {cover === undefined ? "Add cover" : "Change cover"}
                        </Button>
                    </CommandMenu>
                </div>
                <p className="tars-heading text-3xl">Bread</p>
                <p className="pt-2">Flour, water, salt and a night of waiting.</p>
            </div>
        </div>
    );
}

const TEMPLATES = [
    {text: "Who was there, what we decided, and who does what.", title: "Meeting"},
    {text: "Ingredients, steps, and what to change next time.", title: "Recipe"},
    {text: "Three good things, and one for tomorrow.", title: "Day"},
] as const;

/** Notes that are made from templates. */
export function NoteTemplatesDemo() {
    const [notes, setNotes] = useState<readonly Note[]>([]);
    const add = (title: string, text: string) =>
        setNotes([
            {
                created: TODAY,
                edited: TODAY,
                files: [],
                id: crypto.randomUUID(),
                links: [],
                tags: [],
                text,
                time: "11:00",
                title,
            },
            ...notes,
        ]);

    return (
        <div className="tars-paper text-[13px]">
            <div className="flex items-center pb-2">
                <p className="flex-1 px-2.5 font-semibold">All Notes</p>
                <DemoButton
                    aria-label="New note"
                    title="New note"
                    onClick={() => add("New Note", "No additional text")}
                >
                    <Plus />
                </DemoButton>
                <CommandMenu
                    commands={TEMPLATES.map(({text, title}) => ({
                        label: title,
                        run: () => add(title, text),
                    }))}
                    label="New note from"
                >
                    <Button
                        aria-label="New note from a template"
                        className="grid h-7 w-6 cursor-pointer place-content-center rounded-(--tars-radius) hover:bg-(--tars-hover)"
                    >
                        <ChevronDown className="size-3.5" />
                    </Button>
                </CommandMenu>
            </div>
            <div className="max-h-56 min-h-32 overflow-y-auto">
                {notes.length > 0 ? (
                    notes.map((note) => <NoteRow key={note.id} note={note} />)
                ) : (
                    <p className="px-2.5 text-(--tars-faint)">
                        Click the arrow and pick a template.
                    </p>
                )}
            </div>
        </div>
    );
}
