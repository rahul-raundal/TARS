"use client";

import type {Command} from "@/database/menu";
import type {Folder} from "@/notes/sample";
import type {ComponentType, KeyboardEvent, PointerEvent, SVGProps} from "react";

import {ChevronRight, Folder as FolderIcon, FolderPlus, TrashBin} from "@gravity-ui/icons";
import {useState} from "react";

import {useDrag} from "@/database/use-drag";
import {DemoButton} from "@/demos/demo-button";
import {Ask} from "@/notes/ask";
import {useMoreMenu} from "@/notes/more-menu";
import {isInside, sortNotes} from "@/notes/organise";
import {NoteRow, goThroughRows} from "@/notes/rows";
import {FOLDERS, NOTES} from "@/notes/sample";
import {cn} from "@/utils/cn";

/** The places in the sidebar that are not folders of the user. */
const IN_NOTES = "notes";
const DELETED = "deleted";

interface PlaceProps {
    commands?: readonly Command[];
    count: number;
    depth?: number;
    icon: ComponentType<SVGProps<SVGSVGElement>>;
    id: string;
    /** `undefined` if nothing is inside. */
    isOpen?: boolean;
    isOver: boolean;
    isPicked: boolean;
    isRenamed?: boolean;
    name: string;
    onKeyDown?: (event: KeyboardEvent) => void;
    onOpen?: () => void;
    onPick: () => void;
    onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
    onRename?: (name: string) => void;
}

function Place({
    commands = [],
    count,
    depth = 0,
    icon: Icon,
    id,
    isOpen,
    isOver,
    isPicked,
    isRenamed = false,
    name,
    onKeyDown,
    onOpen,
    onPick,
    onPointerDown,
    onRename,
}: PlaceProps) {
    const {menu, openMenu} = useMoreMenu(`Menu of ${name}`, commands);

    return (
        <div
            className={cn(
                "flex h-8 items-center rounded-(--tars-radius) pe-1 hover:bg-(--tars-hover)",
                isPicked && "bg-(--tars-selected) hover:bg-(--tars-selected)",
                isOver && "outline-2 outline-(--tars-mark)",
            )}
            data-drop={id}
            style={{paddingInlineStart: depth * 14}}
            onContextMenu={commands.length > 0 ? openMenu : undefined}
        >
            {isOpen === undefined ? (
                <span className="w-5" />
            ) : (
                <button
                    aria-expanded={isOpen}
                    aria-label={`Inside ${name}`}
                    className="grid h-6 w-5 cursor-pointer place-content-center text-(--tars-faint)"
                    tabIndex={-1}
                    type="button"
                    onClick={onOpen}
                >
                    <ChevronRight className={cn("size-3", isOpen && "rotate-90")} />
                </button>
            )}
            {isRenamed ? (
                <input
                    // The field only appears after the user asked to rename the folder.
                    autoFocus
                    aria-label="Name of the folder"
                    className="db-field min-h-7! min-w-0 flex-1"
                    defaultValue={name}
                    maxLength={30}
                    onBlur={({target}) => onRename?.(target.value)}
                    onFocus={({target}) => target.select()}
                    onKeyDown={(event) => {
                        if (event.key === "Enter") event.currentTarget.blur();
                        if (event.key === "Escape") onRename?.(name);
                    }}
                />
            ) : (
                <button
                    data-row
                    aria-pressed={isPicked}
                    className="flex h-full min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-(--tars-radius) text-start select-none [&_svg]:size-3.5 [&_svg]:shrink-0"
                    type="button"
                    onClick={onPick}
                    onKeyDown={onKeyDown}
                    onPointerDown={onPointerDown}
                >
                    <Icon aria-hidden />
                    <span className="flex-1 truncate">{name}</span>
                    <span className="px-1 text-xs text-(--tars-faint)">{count}</span>
                </button>
            )}
            {commands.length > 0 ? menu : null}
        </div>
    );
}

/** Folders that can be made, renamed, moved and deleted, and notes to put in them. */
export function FoldersDemo() {
    const [folders, setFolders] = useState(FOLDERS);
    const [places, setPlaces] = useState<Readonly<Record<string, string>>>(() =>
        Object.fromEntries(NOTES.map(({folder = IN_NOTES, id}) => [id, folder])),
    );
    const [open, setOpen] = useState<readonly string[]>(["personal"]);
    const [picked, setPicked] = useState("travel");
    const [renamed, setRenamed] = useState<string>();
    const [asked, setAsked] = useState<Folder>();

    const isIn = (place: string) => NOTES.filter(({id}) => places[id] === place);
    const inside = (parent: string | undefined) =>
        folders
            .filter((folder) => folder.parent === parent)
            .toSorted((a, b) => a.name.localeCompare(b.name, "en"));
    const toggle = (id: string) =>
        setOpen(open.includes(id) ? open.filter((other) => other !== id) : [...open, id]);

    const moveFolder = (id: string, parent: string | undefined) => {
        if (parent !== undefined && isInside(folders, parent, id)) return;
        setFolders(
            folders.map((folder) => {
                if (folder.id !== id) return folder;

                return {
                    id: folder.id,
                    name: folder.name,
                    ...(parent === undefined ? {} : {parent}),
                };
            }),
        );
        if (parent !== undefined) setOpen([...open, parent]);
    };
    const addFolder = (parent?: string) => {
        const id = crypto.randomUUID();

        setFolders([...folders, {id, name: "New Folder", ...(parent && {parent})}]);
        if (parent !== undefined) setOpen([...open, parent]);
        setPicked(id);
        setRenamed(id);
    };
    const deleteFolder = ({id}: Folder) => {
        const gone = folders.filter((folder) => isInside(folders, folder.id, id));
        const ids = gone.map(({id}) => id);

        setPlaces(
            Object.fromEntries(
                Object.entries(places).map(([note, place]) => [
                    note,
                    ids.includes(place) ? DELETED : place,
                ]),
            ),
        );
        setFolders(folders.filter(({id}) => !ids.includes(id)));
        setPicked(DELETED);
    };
    const rename = (id: string, name: string) => {
        setRenamed(undefined);
        if (name.trim() === "") return;
        setFolders(
            folders.map((folder) => (folder.id === id ? {...folder, name: name.trim()} : folder)),
        );
    };

    const {drag, grab, label} = useDrag<{id: string; kind: "folder" | "note"}>(
        ({id, kind}, place) => {
            if (kind === "note") setPlaces({...places, [id]: place});
            else if (folders.some((folder) => folder.id === place)) moveFolder(id, place);
        },
    );
    const canDrop = (place: string) =>
        drag?.over === place &&
        (drag.item.kind === "note" ||
            (folders.some(({id}) => id === place) && !isInside(folders, place, drag.item.id)));

    const showFolder = (folder: Folder, depth: number) => {
        const {id, name, parent} = folder;
        const children = inside(id);
        const isOpen = children.length > 0 ? open.includes(id) : undefined;

        return (
            <div key={id}>
                <Place
                    commands={[
                        {label: "Rename", run: () => setRenamed(id)},
                        {label: "New Folder Inside", run: () => addFolder(id)},
                        ...(parent === undefined
                            ? []
                            : [
                                  {
                                      label: "Move to Top Level",
                                      run: () => moveFolder(id, undefined),
                                  },
                              ]),
                        {label: "Delete Folder", run: () => setAsked(folder)},
                    ]}
                    count={isIn(id).length}
                    depth={depth}
                    icon={FolderIcon}
                    id={id}
                    isOpen={isOpen}
                    isOver={canDrop(id)}
                    isPicked={picked === id}
                    isRenamed={renamed === id}
                    name={name}
                    onKeyDown={(event) => {
                        if (event.key === "F2") setRenamed(id);
                        else if (event.key === "Delete") setAsked(folder);
                        else if (event.key === "ArrowRight" && isOpen === false) toggle(id);
                        else if (event.key === "ArrowLeft" && isOpen) toggle(id);
                        else return;
                        event.preventDefault();
                    }}
                    onOpen={() => toggle(id)}
                    onPick={() => setPicked(id)}
                    onPointerDown={(event) => grab(event, {id, kind: "folder"}, name)}
                    onRename={(name) => rename(id, name)}
                />
                {isOpen ? children.map((child) => showFolder(child, depth + 1)) : null}
            </div>
        );
    };
    const notes = sortNotes(isIn(picked), "Date Edited");

    return (
        <div
            data-database
            className="tars-paper grid gap-4 text-[13px] select-none sm:grid-cols-[210px_1fr]"
            onKeyDown={goThroughRows}
        >
            <div aria-label="Sidebar" className="flex flex-col" role="group">
                <Place
                    count={isIn(IN_NOTES).length}
                    icon={FolderIcon}
                    id={IN_NOTES}
                    isOver={canDrop(IN_NOTES)}
                    isPicked={picked === IN_NOTES}
                    name="Notes"
                    onPick={() => setPicked(IN_NOTES)}
                />
                {inside(undefined).map((folder) => showFolder(folder, 0))}
                <Place
                    count={isIn(DELETED).length}
                    icon={TrashBin}
                    id={DELETED}
                    isOver={canDrop(DELETED)}
                    isPicked={picked === DELETED}
                    name="Recently Deleted"
                    onPick={() => setPicked(DELETED)}
                />
                <DemoButton className="mt-2 self-start" onClick={() => addFolder()}>
                    <FolderPlus aria-hidden /> New Folder
                </DemoButton>
            </div>
            <div aria-label="Notes" className="min-h-64 min-w-0" role="group">
                {asked ? (
                    <Ask
                        action="Delete Folder"
                        text="Folders inside it are deleted too. The notes go to Recently Deleted."
                        title={`Delete “${asked.name}”?`}
                        onClose={() => setAsked(undefined)}
                        onYes={() => deleteFolder(asked)}
                    />
                ) : notes.length > 0 ? (
                    notes.map((note) => (
                        <div
                            key={note.id}
                            className={picked === DELETED ? undefined : "cursor-grab"}
                            onPointerDown={(event) => {
                                if (picked === DELETED) return;
                                grab(event, {id: note.id, kind: "note"}, note.title);
                            }}
                        >
                            <NoteRow note={note} />
                        </div>
                    ))
                ) : (
                    <p className="py-8 text-center text-(--tars-faint)">No Notes</p>
                )}
            </div>
            {label}
        </div>
    );
}
