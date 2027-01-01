"use client";

import type {Command} from "@/database/menu";
import type {Order} from "@/notes/organise";
import type {Note} from "@/notes/sample";

import {ArrowDown, LayoutCells, ListUl, TrashBin} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {CommandMenu} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {Ask} from "@/notes/ask";
import {useMoreMenu} from "@/notes/more-menu";
import {ORDERS, groupNotes, showEdited} from "@/notes/organise";
import {Heading, NoteRow, countNotes, goThroughRows} from "@/notes/rows";
import {NOTES, TODAY} from "@/notes/sample";
import {cn} from "@/utils/cn";

interface CardProps {
    commands: readonly Command[];
    isPicked: boolean;
    note: Note;
    onPick: () => void;
}

/** A note in the gallery, with a small picture of its text. */
function NoteCard({commands, isPicked, note, onPick}: CardProps) {
    const {menu, openMenu} = useMoreMenu(`Menu of ${note.title}`, commands);

    return (
        <div className="relative min-w-0" onContextMenu={openMenu}>
            <button
                aria-pressed={isPicked}
                className="w-full cursor-pointer rounded-(--tars-radius) p-1 text-center aria-pressed:bg-(--tars-selected)"
                type="button"
                onClick={onPick}
            >
                <span
                    aria-hidden
                    className="block h-24 overflow-hidden rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover) p-2 text-start text-[8px] leading-[12px]"
                >
                    <span className="tars-heading block text-[10px]">{note.title}</span>
                    {note.text}
                </span>
                <span className="block truncate pt-1 font-semibold">{note.title}</span>
                <span className="block text-xs">{showEdited(note, TODAY)}</span>
            </button>
            <span className="absolute end-2 top-2">{menu}</span>
        </div>
    );
}

const FIRST: readonly Note[] = NOTES.filter(({id}) =>
    ["trip-plan", "meeting", "packing", "announcement", "gifts", "books", "garden"].includes(id),
);

/** A list of notes with its order, its groups and its two forms. */
export function NotesListDemo() {
    const [notes, setNotes] = useState(FIRST);
    const [order, setOrder] = useState<Order>("Date Edited");
    const [isByDate, setIsByDate] = useState(true);
    const [isGallery, setIsGallery] = useState(false);
    const [picked, setPicked] = useState("trip-plan");
    const remove = (id: string) => setNotes(notes.filter((note) => note.id !== id));
    const commandsOf = (note: Note): Command[] => [
        {
            label: note.isPinned ? "Unpin Note" : "Pin Note",
            run: () =>
                setNotes(
                    notes.map((other) =>
                        other.id === note.id ? {...other, isPinned: !other.isPinned} : other,
                    ),
                ),
        },
        {
            label: "Duplicate Note",
            run: () => {
                const id = crypto.randomUUID();

                setNotes([
                    ...notes,
                    {
                        ...note,
                        created: TODAY,
                        edited: TODAY,
                        id,
                        isPinned: false,
                        time: "11:00",
                        title: `${note.title} copy`,
                    },
                ]);
                setPicked(id);
            },
        },
        {label: "Delete Note", run: () => remove(note.id)},
    ];

    return (
        <div className="tars-paper text-[13px]">
            <div className="flex items-center gap-1 pb-1">
                <div className="min-w-0 flex-1 px-2.5">
                    <p className="font-semibold">All Notes</p>
                    <p className="text-xs text-(--tars-faint)">{countNotes(notes.length)}</p>
                </div>
                <CommandMenu
                    commands={[
                        ...ORDERS.map((name) => ({
                            isOn: name === order,
                            label: name,
                            run: () => setOrder(name),
                        })),
                        {
                            isOn: isByDate,
                            label: "Group by Date",
                            run: () => setIsByDate(!isByDate),
                        },
                    ]}
                    label="Sort Notes By"
                >
                    <Button className="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-(--tars-radius) px-2 hover:bg-(--tars-hover) [&_svg]:size-3.5">
                        Sort <ArrowDown aria-hidden />
                    </Button>
                </CommandMenu>
                <DemoButton
                    aria-label={isGallery ? "Show as a list" : "Show as a gallery"}
                    title={isGallery ? "Show as a list" : "Show as a gallery"}
                    onClick={() => setIsGallery(!isGallery)}
                >
                    {isGallery ? <ListUl /> : <LayoutCells />}
                </DemoButton>
            </div>
            <div onKeyDown={isGallery ? undefined : goThroughRows}>
                {groupNotes(notes, {isByDate, order, today: TODAY}).map((group) => (
                    <div key={group.name ?? ""}>
                        {group.name === undefined ? null : <Heading>{group.name}</Heading>}
                        <div
                            className={cn(
                                isGallery && "grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))]",
                            )}
                        >
                            {group.notes.map((note) =>
                                isGallery ? (
                                    <NoteCard
                                        key={note.id}
                                        commands={commandsOf(note)}
                                        isPicked={note.id === picked}
                                        note={note}
                                        onPick={() => setPicked(note.id)}
                                    />
                                ) : (
                                    <NoteRow
                                        key={note.id}
                                        commands={commandsOf(note)}
                                        isPicked={note.id === picked}
                                        note={note}
                                        onKeyDown={({key}) => {
                                            if (key === "Delete") remove(note.id);
                                        }}
                                        onPick={() => setPicked(note.id)}
                                    />
                                ),
                            )}
                        </div>
                    </div>
                ))}
                {notes.length === 0 ? (
                    <p className="py-8 text-center text-(--tars-faint)">No Notes</p>
                ) : null}
            </div>
        </div>
    );
}

/** Notes that were deleted, and how long each one stays. */
const GONE: readonly {days: number; id: string}[] = [
    {days: 30, id: "gifts"},
    {days: 18, id: "bike"},
    {days: 1, id: "garden"},
];

export function DeletedDemo() {
    const [gone, setGone] = useState(GONE);
    const [restored, setRestored] = useState<readonly string[]>([]);
    const [asked, setAsked] = useState<Note>();
    const titleOf = (id: string) => NOTES.find((note) => note.id === id)?.title ?? "";
    const remove = (id: string) => setGone(gone.filter((other) => other.id !== id));

    return (
        <div className="tars-paper text-[13px]">
            <p className="flex items-center gap-2 px-2.5 pb-1 font-semibold">
                <TrashBin aria-hidden className="size-3.5" /> Recently Deleted
            </p>
            {asked ? (
                <Ask
                    action="Delete Forever"
                    text="You can't undo this."
                    title={`Delete “${asked.title}” forever?`}
                    onClose={() => setAsked(undefined)}
                    onYes={() => remove(asked.id)}
                />
            ) : (
                gone.map(({days, id}) => {
                    const note = NOTES.find((note) => note.id === id);

                    return note ? (
                        <NoteRow
                            key={id}
                            commands={[
                                {
                                    label: "Restore",
                                    run: () => {
                                        remove(id);
                                        setRestored([...restored, id]);
                                    },
                                },
                                {label: "Delete Forever", run: () => setAsked(note)},
                            ]}
                            detail={days === 1 ? "1 day left" : `${days} days left`}
                            note={note}
                        />
                    ) : null;
                })
            )}
            {gone.length === 0 ? (
                <p className="py-8 text-center text-(--tars-faint)">No Notes</p>
            ) : null}
            <p
                aria-live="polite"
                className="min-h-8 border-t border-(--tars-line) px-2.5 pt-2 text-xs text-(--tars-faint)"
            >
                {restored.length > 0
                    ? `Back in your notes: ${restored.map(titleOf).join(", ")}`
                    : ""}
            </p>
        </div>
    );
}
