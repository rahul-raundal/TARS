"use client";

import type {ExampleNote} from "./notes";
import type {ComponentType, SVGProps} from "react";

import {
    Calendar,
    FileText,
    Folder,
    Gear,
    GraphNode,
    LayoutSideContentLeft,
    Minus,
    PencilToSquare,
    Square,
    TrashBin,
    Xmark,
} from "@gravity-ui/icons";
import {useState} from "react";

import {Editor} from "@/editor/editor";
import {cn} from "@/utils/cn";

import {NOTES} from "./notes";

const GROUPS = ["Pinned", "Today", "Previous 30 Days"] as const;

type Place = "All Notes" | ExampleNote["folder"];

const PLACES: {icon: ComponentType<SVGProps<SVGSVGElement>>; name: Place}[] = [
    {icon: FileText, name: "All Notes"},
    {icon: Folder, name: "Notes"},
    {icon: Folder, name: "Personal"},
    {icon: Folder, name: "Work"},
];

const ROW = "flex h-7 items-center gap-2 rounded-(--tars-radius) px-2 text-start [&_svg]:size-3.5";

function notesIn(place: Place) {
    return NOTES.filter(({folder}) => place === "All Notes" || folder === place);
}

function Sidebar({onPick, place}: {onPick: (place: Place) => void; place: Place}) {
    return (
        <div className="tars-part flex w-[172px] shrink-0 flex-col p-2 text-[13px] max-lg:hidden">
            <LayoutSideContentLeft aria-hidden className="m-2 size-4 text-(--tars-faint)" />
            {PLACES.map(({icon: Icon, name}) => (
                <button
                    key={name}
                    aria-pressed={name === place}
                    className={cn(
                        ROW,
                        "cursor-pointer hover:bg-(--tars-hover) aria-pressed:bg-(--tars-selected)",
                    )}
                    type="button"
                    onClick={() => onPick(name)}
                >
                    <Icon />
                    <span className="flex-1">{name}</span>
                    <span className="text-xs text-(--tars-faint)">{notesIn(name).length}</span>
                </button>
            ))}
            <div aria-hidden className="contents">
                <div className={ROW}>
                    <Calendar />
                    Calendar
                </div>
                <div className={ROW}>
                    <TrashBin />
                    Recently Deleted
                </div>
                <div className="uppercase-look mt-3 px-2 text-xs font-semibold text-(--tars-faint)">
                    Tags
                </div>
                <div className="flex gap-1 p-2 text-xs">
                    {["#idea", "#trip"].map((tag) => (
                        <span key={tag} className="rounded-full bg-(--tars-fill) px-2 py-0.5">
                            {tag}
                        </span>
                    ))}
                </div>
                <div className="mt-auto flex gap-3 p-2 text-(--tars-faint) [&_svg]:size-4">
                    <GraphNode />
                    <Gear />
                </div>
            </div>
        </div>
    );
}

interface NoteListProps {
    notes: readonly ExampleNote[];
    onPick: (note: ExampleNote) => void;
    open: ExampleNote;
    place: Place;
}

function NoteList({notes, onPick, open, place}: NoteListProps) {
    return (
        <div className="tars-part flex w-[212px] shrink-0 flex-col p-2 text-[13px] max-sm:hidden">
            <div className="flex items-center justify-between p-2 font-semibold">
                {place}
                <PencilToSquare aria-hidden className="size-4 text-(--tars-faint)" />
            </div>
            {GROUPS.map((group) => {
                const inGroup = notes.filter((note) => note.group === group);

                return inGroup.length > 0 ? (
                    <div key={group} className="flex flex-col">
                        <div className="uppercase-look px-2 pt-2 pb-1 text-xs font-semibold text-(--tars-faint)">
                            {group}
                        </div>
                        {inGroup.map((note) => (
                            <button
                                key={note.title}
                                aria-pressed={note === open}
                                className="cursor-pointer rounded-(--tars-radius) px-2.5 py-2 text-start leading-[18px] hover:bg-(--tars-hover) aria-pressed:bg-(--tars-selected)"
                                type="button"
                                onClick={() => onPick(note)}
                            >
                                <span className="block truncate font-semibold">{note.title}</span>
                                <span className="block truncate text-xs">
                                    {note.when}
                                    <span className="ps-2 opacity-70">{note.preview}</span>
                                </span>
                            </button>
                        ))}
                    </div>
                ) : null;
            })}
        </div>
    );
}

/** The window of Tars with a few notes. They can be opened and changed. */
export function TarsWindow({className}: {className?: string}) {
    const [place, setPlace] = useState<Place>("All Notes");
    const [chosen, setChosen] = useState(NOTES[0]);
    const notes = notesIn(place);
    const open = notes.find((note) => note === chosen) ?? notes[0];

    if (!open) return null;

    return (
        <div
            aria-label="Example of the Tars window"
            className={cn("tars-window flex w-full text-(--tars-ink)", className)}
            role="group"
        >
            <Sidebar place={place} onPick={setPlace} />
            <NoteList notes={notes} open={open} place={place} onPick={setChosen} />
            <div className="tars-part flex min-w-0 flex-1 flex-col">
                <div
                    aria-hidden
                    className="flex justify-end gap-5 px-4 py-3 text-(--tars-faint) [&_svg]:size-3.5"
                >
                    <Minus />
                    <Square />
                    <Xmark />
                </div>
                <div className="mx-auto w-full max-w-[560px] flex-1 px-6 pb-8">
                    <p className="pb-4 text-center text-xs text-(--tars-faint)">{open.date}</p>
                    <p className="tars-heading pb-3 text-[30px] leading-9 tracking-tight">
                        {open.title}
                    </p>
                    <Editor
                        key={open.title}
                        label={`Example note: ${open.title}`}
                        placeholder="Type / for blocks"
                        start={open.blocks}
                    />
                </div>
            </div>
        </div>
    );
}
