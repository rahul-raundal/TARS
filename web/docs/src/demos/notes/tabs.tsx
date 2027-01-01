"use client";

import type {Note} from "@/notes/sample";

import {Xmark} from "@gravity-ui/icons";
import {useState} from "react";

import {DemoButton} from "@/demos/demo-button";
import {NOTES} from "@/notes/sample";
import {cn} from "@/utils/cn";

interface Tab {
    readonly id: number;
    readonly note: string;
}

const FIRST: Note | undefined = NOTES[0];

/** Notes that link to each other, open in tabs. */
export function TabsDemo() {
    const [tabs, setTabs] = useState<readonly Tab[]>([
        {id: 1, note: "trip-plan"},
        {id: 2, note: "meeting"},
    ]);
    const [shown, setShown] = useState(1);
    const open = tabs.find(({id}) => id === shown);
    const note = NOTES.find(({id}) => id === open?.note) ?? FIRST;

    if (!note) return null;

    const follow = (to: string, isInTab: boolean) => {
        if (isInTab) {
            const id = Math.max(...tabs.map(({id}) => id)) + 1;
            const at = tabs.findIndex((tab) => tab.id === shown) + 1;

            setTabs(tabs.toSpliced(at, 0, {id, note: to}));
            setShown(id);
        } else {
            setTabs(tabs.map((tab) => (tab.id === shown ? {...tab, note: to} : tab)));
        }
    };
    const close = (id: number) => {
        const at = tabs.findIndex((tab) => tab.id === id);
        const left = tabs.toSpliced(at, 1);

        setTabs(left);
        if (id === shown) setShown(left[Math.min(at, left.length - 1)]?.id ?? shown);
    };
    const linked = [
        {
            ids: note.links,
            title: "Links",
        },
        {
            ids: NOTES.filter(({links}) => links.includes(note.id)).map(({id}) => id),
            title: "Backlinks",
        },
    ];

    return (
        <div className="tars-paper text-[13px]">
            {/* Like in Tars, one tab alone isn't shown. */}
            {tabs.length > 1 ? (
                <div className="-mt-1 flex gap-1 overflow-x-auto border-b border-(--tars-line) pb-2">
                    {tabs.map((tab) => {
                        const title = NOTES.find(({id}) => id === tab.note)?.title ?? "";

                        return (
                            <div
                                key={tab.id}
                                className={cn(
                                    "flex h-7 max-w-44 min-w-20 flex-1 items-center rounded-(--tars-radius) pe-1",
                                    tab.id === shown
                                        ? "bg-(--tars-fill)"
                                        : "text-(--tars-faint) hover:bg-(--tars-hover)",
                                )}
                                onAuxClick={({button}) => {
                                    if (button === 1) close(tab.id);
                                }}
                            >
                                <button
                                    aria-pressed={tab.id === shown}
                                    className="h-full min-w-0 flex-1 cursor-pointer truncate ps-2 text-start"
                                    type="button"
                                    onClick={() => setShown(tab.id)}
                                >
                                    {title}
                                </button>
                                <button
                                    aria-label={`Close ${title}`}
                                    className="grid size-5 cursor-pointer place-content-center rounded hover:bg-(--tars-selected)"
                                    type="button"
                                    onClick={() => close(tab.id)}
                                >
                                    <Xmark className="size-3" />
                                </button>
                            </div>
                        );
                    })}
                </div>
            ) : null}
            <p className="tars-heading pt-3 text-2xl">{note.title}</p>
            <p className="pt-1 text-sm">{note.text}</p>
            {linked.map(({ids, title}) =>
                ids.length > 0 ? (
                    <div key={title} className="pt-3">
                        <p className="text-xs text-(--tars-faint)">{title}</p>
                        <div className="-ms-2 flex flex-wrap">
                            {ids.map((id) => (
                                <DemoButton
                                    key={id}
                                    className="text-(--tars-link) underline underline-offset-4"
                                    onClick={(event) => follow(id, event.ctrlKey || event.metaKey)}
                                >
                                    {NOTES.find((note) => note.id === id)?.title}
                                </DemoButton>
                            ))}
                        </div>
                    </div>
                ) : null,
            )}
        </div>
    );
}
