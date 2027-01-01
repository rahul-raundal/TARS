"use client";

import type {Command} from "@/database/menu";
import type {KeyboardEvent, PointerEvent, ReactNode} from "react";

import type {Note} from "./sample";

import {cn} from "@/utils/cn";

import {useMoreMenu} from "./more-menu";
import {showEdited} from "./organise";
import {TODAY} from "./sample";

/** Up and Down go to the button above or below, as in the lists of Tars. */
export function goThroughRows(event: KeyboardEvent<HTMLElement>) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    if (!(event.target instanceof HTMLElement) || !event.target.matches("[data-row]")) return;
    const rows = [...event.currentTarget.querySelectorAll<HTMLElement>("[data-row]")];
    const next = rows[rows.indexOf(event.target) + (event.key === "ArrowDown" ? 1 : -1)];

    event.preventDefault();
    next?.focus();
    next?.click();
}

/** The name of a part of a list. */
export function Heading({children}: {children: ReactNode}) {
    return (
        <p className="uppercase-look px-2.5 pt-2 pb-1 text-xs font-semibold text-(--tars-faint)">
            {children}
        </p>
    );
}

interface NoteRowProps {
    commands?: readonly Command[];
    /** Instead of when it was edited. */
    detail?: string;
    isPicked?: boolean;
    note: Note;
    onKeyDown?: (event: KeyboardEvent) => void;
    onPick?: () => void;
    onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
}

/** A note in a list: its title, when it was edited, and how it starts. */
export function NoteRow({commands = [], detail, isPicked = false, note, ...events}: NoteRowProps) {
    const {menu, openMenu} = useMoreMenu(`Menu of ${note.title}`, commands);
    const {onKeyDown, onPick, onPointerDown} = events;
    const text = (
        <>
            <span className="block truncate font-semibold">{note.title}</span>
            <span className="block truncate text-xs">
                {detail ?? showEdited(note, TODAY)}
                <span className="ps-2 opacity-70">{note.text}</span>
            </span>
        </>
    );
    const shape = "min-w-0 flex-1 px-2.5 py-2 text-start leading-[18px]";

    return (
        <div
            className={cn(
                "flex items-center rounded-(--tars-radius) pe-1",
                isPicked && "bg-(--tars-selected)",
                onPick && !isPicked && "hover:bg-(--tars-hover)",
            )}
            onContextMenu={commands.length > 0 ? openMenu : undefined}
        >
            {onPick ? (
                <button
                    data-row
                    aria-pressed={isPicked}
                    className={cn(shape, "cursor-pointer rounded-(--tars-radius) select-none")}
                    type="button"
                    onClick={onPick}
                    onKeyDown={onKeyDown}
                    onPointerDown={onPointerDown}
                >
                    {text}
                </button>
            ) : (
                <div className={shape}>{text}</div>
            )}
            {commands.length > 0 ? menu : null}
        </div>
    );
}

/** The notes that a rule or a search found, or a line that there are none. */
export function FoundNotes({notes}: {notes: readonly Note[]}) {
    if (notes.length === 0) return <p className="py-8 text-center text-(--tars-faint)">No Notes</p>;

    return (
        <ul>
            {notes.map((note) => (
                <li key={note.id}>
                    <NoteRow note={note} />
                </li>
            ))}
        </ul>
    );
}

/** `1 note` or `3 notes`. */
export const countNotes = (count: number) => `${count} ${count === 1 ? "note" : "notes"}`;
