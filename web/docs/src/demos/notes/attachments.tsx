"use client";

import type {FileKind} from "@/notes/sample";

import {FileText, Globe, MusicNote} from "@gravity-ui/icons";
import {useState} from "react";

import {DemoButton} from "@/demos/demo-button";
import {Landscape} from "@/demos/landscape";
import {NOTES} from "@/notes/sample";

const KINDS = {
    Audio: {Icon: MusicNote, none: "No Audio"},
    Documents: {Icon: FileText, none: "No Documents"},
    "Photos & Videos": {Icon: undefined, none: "No Photos or Videos"},
    Websites: {Icon: Globe, none: "No Websites"},
} as const;
const ORDER: readonly FileKind[] = ["Photos & Videos", "Audio", "Documents", "Websites"];
const FILES = NOTES.flatMap(({files, title}) => files.map((file) => ({...file, title})));

/** Every file of the notes, by kind. */
export function AttachmentsDemo() {
    const [kind, setKind] = useState<FileKind>("Photos & Videos");
    const [shown, setShown] = useState<string>();
    const {Icon, none} = KINDS[kind];
    const files = FILES.filter((file) => file.kind === kind);

    return (
        <div className="tars-paper text-[13px]">
            <div aria-label="Kind" className="flex flex-wrap gap-1 pb-3" role="group">
                {ORDER.map((name) => (
                    <DemoButton
                        key={name}
                        aria-pressed={name === kind}
                        onClick={() => setKind(name)}
                    >
                        {name} {FILES.filter((file) => file.kind === name).length}
                    </DemoButton>
                ))}
            </div>
            <div className="grid min-h-40 grid-cols-2 content-start gap-2 sm:grid-cols-3">
                {files.map(({name, title}) => (
                    <button
                        key={name}
                        className="min-w-0 cursor-pointer rounded-(--tars-radius) border border-(--tars-line) p-1.5 text-start hover:bg-(--tars-hover)"
                        type="button"
                        onClick={() => setShown(title)}
                    >
                        <span className="grid h-20 place-content-center overflow-hidden rounded bg-(--tars-fill)">
                            {Icon ? (
                                <Icon aria-hidden className="size-6 text-(--tars-faint)" />
                            ) : (
                                <Landscape className="h-20 w-full" />
                            )}
                        </span>
                        <span className="block truncate pt-1.5 text-center font-semibold">
                            {name}
                        </span>
                        <span className="block truncate text-center text-xs text-(--tars-faint)">
                            {title}
                        </span>
                    </button>
                ))}
                {files.length === 0 ? <p className="text-(--tars-faint)">{none}</p> : null}
            </div>
            <p aria-live="polite" className="min-h-5 pt-2 text-xs text-(--tars-faint)">
                {shown === undefined ? "" : `This file is in “${shown}”.`}
            </p>
        </div>
    );
}
