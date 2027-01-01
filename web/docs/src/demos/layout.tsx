"use client";

import type {KeyboardEvent, PointerEvent} from "react";

import {ChevronRight, Plus} from "@gravity-ui/icons";
import {Fragment, useRef, useState} from "react";

import {Editor} from "@/editor/editor";
import {makeBlocks} from "@/editor/blocks";

import {DemoButton} from "./demo-button";

const PROS = makeBlocks(
    {kind: "h3", text: "Train"},
    {kind: "bullet", text: "Time to read"},
    {kind: "bullet", text: "Ends in the centre"},
);
const CONS = makeBlocks(
    {kind: "h3", text: "Car"},
    {kind: "bullet", text: "Room for the tent"},
    {kind: "bullet", text: "Stop anywhere"},
);

const limit = (share: number) => Math.min(80, Math.max(20, Math.round(share)));

export function ColumnsDemo() {
    const row = useRef<HTMLDivElement>(null);
    const [share, setShare] = useState(50);

    const drag = (event: PointerEvent<HTMLDivElement>) => {
        const box = row.current?.getBoundingClientRect();

        if (!box || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
        setShare(limit(((event.clientX - box.left) / box.width) * 100));
    };

    const press = (event: KeyboardEvent) => {
        const by = {ArrowLeft: -5, ArrowRight: 5}[event.key];

        if (by === undefined) return;
        event.preventDefault();
        setShare(limit(share + by));
    };

    return (
        <div className="tars-paper">
            <div ref={row} className="flex">
                <div className="min-w-0 pe-3" style={{width: `${share}%`}}>
                    <Editor label="Left column" start={PROS} />
                </div>
                <div
                    aria-label="Width of the columns"
                    aria-orientation="vertical"
                    aria-valuemax={80}
                    aria-valuemin={20}
                    aria-valuenow={share}
                    className="relative z-1 -mx-1.5 flex w-3 shrink-0 cursor-col-resize touch-none justify-center rounded after:w-0.5 after:rounded after:bg-(--tars-line) hover:after:bg-(--tars-mark)"
                    role="separator"
                    tabIndex={0}
                    onKeyDown={press}
                    onPointerDown={(event) =>
                        event.currentTarget.setPointerCapture(event.pointerId)
                    }
                    onPointerMove={drag}
                />
                <div className="min-w-0 flex-1 ps-3">
                    <Editor label="Right column" start={CONS} />
                </div>
            </div>
        </div>
    );
}

const CELLS = [
    ["", "Train", "Car"],
    ["Time", "4 h", "5 h"],
    ["Price", "€39", "€60"],
];

export function TableDemo() {
    const table = useRef<HTMLTableElement>(null);
    const [cells, setCells] = useState(CELLS);
    const [hasHeader, setHasHeader] = useState(true);
    const width = cells[0]?.length ?? 0;

    const change = (row: number, column: number, text: string) =>
        setCells(
            cells.map((line, at) =>
                at === row ? line.map((cell, other) => (other === column ? text : cell)) : line,
            ),
        );

    const goDown = (row: number, column: number) =>
        table.current
            ?.querySelectorAll<HTMLInputElement>("input")
            [(row + 1) * width + column]?.focus();

    return (
        <div className="tars-paper flex flex-col gap-3">
            <div className="overflow-x-auto">
                <table ref={table} className="w-full min-w-[280px] border-collapse text-sm">
                    <tbody>
                        {cells.map((line, row) => (
                            <tr key={row}>
                                {line.map((cell, column) => (
                                    <td
                                        key={column}
                                        className={`border border-(--tars-line) p-0 ${hasHeader && row === 0 ? "bg-(--tars-fill) font-semibold" : ""}`}
                                    >
                                        <input
                                            aria-label={`Row ${row + 1}, column ${column + 1}`}
                                            className="w-full bg-transparent px-2.5 py-1.5 text-(--tars-ink) outline-none focus:shadow-[inset_0_0_0_2px_var(--tars-mark)]"
                                            size={6}
                                            value={cell}
                                            onChange={({target}) =>
                                                change(row, column, target.value)
                                            }
                                            onKeyDown={(event) => {
                                                if (event.key === "Enter") goDown(row, column);
                                            }}
                                        />
                                    </td>
                                ))}
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
            <div className="flex flex-wrap gap-1">
                <DemoButton
                    onClick={() => setCells([...cells, Array.from({length: width}, () => "")])}
                >
                    <Plus /> Row
                </DemoButton>
                <DemoButton
                    disabled={width >= 6}
                    onClick={() => setCells(cells.map((line) => [...line, ""]))}
                >
                    <Plus /> Column
                </DemoButton>
                <DemoButton aria-pressed={hasHeader} onClick={() => setHasHeader(!hasHeader)}>
                    Header row
                </DemoButton>
            </div>
        </div>
    );
}

const HEADINGS = [
    {level: 0, text: "Before we go"},
    {level: 1, text: "Papers"},
    {level: 1, text: "Clothes"},
    {level: 0, text: "On the way"},
    {level: 0, text: "Ideas"},
];

export function ContentsDemo() {
    const page = useRef<HTMLDivElement>(null);

    const show = (index: number) => {
        const heading = page.current?.children[index];

        if (heading instanceof HTMLElement) {
            page.current?.scrollTo({behavior: "smooth", top: heading.offsetTop});
        }
    };

    return (
        <div className="tars-paper flex gap-6 text-sm">
            <div className="flex w-36 shrink-0 flex-col items-start gap-1">
                {HEADINGS.map(({level, text}, index) => (
                    <button
                        key={text}
                        className="cursor-pointer rounded px-1 text-start text-(--tars-faint) underline underline-offset-4 hover:text-(--tars-ink)"
                        style={{marginInlineStart: level * 16}}
                        type="button"
                        onClick={() => show(index)}
                    >
                        {text}
                    </button>
                ))}
            </div>
            <div
                ref={page}
                aria-label="Example page"
                className="relative h-44 flex-1 overflow-y-auto border-s border-(--tars-line) ps-6"
                role="region"
                tabIndex={0}
            >
                {HEADINGS.map(({level, text}) => (
                    <div key={text} className="pb-5">
                        <p className={`tars-heading pb-2 ${level ? "text-base" : "text-xl"}`}>
                            {text}
                        </p>
                        <div className="h-2 w-full rounded bg-(--tars-fill)" />
                        <div className="mt-2 h-2 w-3/5 rounded bg-(--tars-fill)" />
                    </div>
                ))}
                <div className="h-20" />
            </div>
        </div>
    );
}

const PAGES = ["Travel", "Trip plan", "Hotels"];

export function BreadcrumbDemo() {
    const [open, setOpen] = useState(2);

    return (
        <div className="tars-paper">
            <div className="flex flex-wrap items-center gap-1 text-sm text-(--tars-faint)">
                {PAGES.slice(0, open + 1).map((page, index) => (
                    <Fragment key={page}>
                        {index > 0 ? <ChevronRight aria-hidden className="size-3" /> : null}
                        <DemoButton
                            aria-current={index === open ? "page" : undefined}
                            onClick={() => setOpen(index)}
                        >
                            {page}
                        </DemoButton>
                    </Fragment>
                ))}
            </div>
            <p className="tars-heading pt-3 text-2xl">{PAGES[open]}</p>
            {open < PAGES.length - 1 ? (
                <DemoButton
                    className="mt-2 underline underline-offset-4"
                    onClick={() => setOpen(open + 1)}
                >
                    {PAGES[open + 1]}
                </DemoButton>
            ) : (
                <p className="pt-2 text-sm text-(--tars-faint)">Click a name above to go up.</p>
            )}
        </div>
    );
}
