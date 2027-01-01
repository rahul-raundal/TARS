"use client";

import {ChevronUp, Xmark} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {CommandMenu} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";

/** The corner of the screen with the icon of Tars, and the small window of a quick note. */
export function QuickNotesDemo() {
    const [notes, setNotes] = useState<readonly string[]>([]);
    /** The place of the open note. */
    const [open, setOpen] = useState<number>();
    const [isAlwaysNew, setIsAlwaysNew] = useState(false);
    const [answer, setAnswer] = useState("");

    const start = () => {
        setAnswer("");
        if (notes.length > 0 && !isAlwaysNew) {
            setOpen(notes.length - 1);

            return;
        }
        setNotes([...notes, ""]);
        setOpen(notes.length);
    };

    return (
        <div className="tars-paper p-3! text-[13px]">
            <div className="flex h-60 flex-col justify-end rounded-(--tars-radius) bg-(--tars-fill)">
                <div className="flex flex-1 items-center justify-center p-3">
                    {open === undefined ? (
                        <p aria-live="polite" className="text-(--tars-faint)">
                            {answer}
                        </p>
                    ) : (
                        <div aria-label="Quick note" className="db-box w-72 p-0!" role="group">
                            <div className="flex items-center border-b border-(--tars-line) ps-3">
                                <p className="flex-1 truncate font-semibold">
                                    {notes[open]?.split("\n")[0] || "New Note"}
                                </p>
                                <DemoButton
                                    aria-label="Close"
                                    title="Close"
                                    onClick={() => setOpen(undefined)}
                                >
                                    <Xmark />
                                </DemoButton>
                            </div>
                            <textarea
                                // The cursor is in the note at once, as in Tars.

                                autoFocus
                                aria-label="Text of the quick note"
                                className="block h-24 w-full resize-none bg-transparent px-3 py-2 outline-none"
                                maxLength={200}
                                value={notes[open]}
                                onChange={({target}) => setNotes(notes.with(open, target.value))}
                            />
                        </div>
                    )}
                </div>
                <div className="flex items-center justify-end gap-1 border-t border-(--tars-line) px-2 py-1">
                    <ChevronUp aria-hidden className="size-3.5 text-(--tars-faint)" />
                    <CommandMenu
                        commands={[
                            {
                                label: "Open Tars",
                                run: () => setAnswer("The window of Tars opens."),
                            },
                            {
                                label: "Quick Note",
                                // The menu first gives the focus back to its button.
                                run: () => setTimeout(start, 50),
                            },
                            {
                                label: "Quit Tars",
                                run: () => {
                                    setOpen(undefined);
                                    setAnswer(
                                        "Tars is off. There are no reminders until you open it.",
                                    );
                                },
                            },
                        ]}
                        label="Tars beside the clock"
                    >
                        <Button
                            aria-label="Tars beside the clock"
                            className="grid size-7 cursor-pointer place-content-center rounded hover:bg-(--tars-hover) data-pressed:bg-(--tars-hover)"
                        >
                            {/* eslint-disable-next-line @next/next/no-img-element -- a small SVG needs no resizing */}
                            <img alt="" className="size-4" height={16} src="/tars.svg" width={16} />
                        </Button>
                    </CommandMenu>
                    <span className="px-1 text-xs">10:42</span>
                </div>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
                <label className="flex cursor-pointer items-center gap-2">
                    <input
                        checked={isAlwaysNew}
                        className="size-4 cursor-pointer accent-(--tars-mark)"
                        type="checkbox"
                        onChange={({target}) => setIsAlwaysNew(target.checked)}
                    />
                    Always start a new note
                </label>
                <p aria-live="polite" className="text-xs text-(--tars-faint)">
                    Quick Notes: {notes.length === 1 ? "1 note" : `${notes.length} notes`}
                </p>
            </div>
        </div>
    );
}
