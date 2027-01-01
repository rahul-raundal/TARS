"use client";

import type {Forces, Group} from "@/notes/graph";
import type {Display} from "@/notes/graph-view";

import {CirclePlay, CircleStop, Plus, Sliders, Xmark} from "@gravity-ui/icons";
import {useEffect, useMemo, useState} from "react";

import {Pick} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {FORCES, makeGraph} from "@/notes/graph";
import {GraphView} from "@/notes/graph-view";
import {FOLDERS, NOTES} from "@/notes/sample";

const DISPLAY: Display = {dotSize: 1, hasArrows: false, lineWidth: 1, textFade: 0};
const COLOURS = [
    "red",
    "orange",
    "yellow",
    "green",
    "blue",
    "purple",
    "pink",
    "brown",
    "grey",
] as const;
/** How long each note of the time-lapse waits for the next. */
const PAUSE = 450;

interface SliderProps {
    label: string;
    max: number;
    min?: number;
    onChange: (value: number) => void;
    step: number;
    value: number;
}

function Slider({label, onChange, value, ...range}: SliderProps) {
    return (
        <label className="block py-1">
            <span className="flex justify-between">
                {label} <span className="text-(--tars-faint)">{value}</span>
            </span>
            <input
                className="w-full cursor-pointer accent-(--tars-mark)"
                min={0}
                type="range"
                value={value}
                onChange={({target}) => onChange(target.valueAsNumber)}
                {...range}
            />
        </label>
    );
}

interface SwitchProps {
    isOn: boolean;
    label: string;
    onChange: (isOn: boolean) => void;
}

function Switch({isOn, label, onChange}: SwitchProps) {
    return (
        <label className="flex cursor-pointer items-center justify-between gap-2 py-1">
            {label}
            <input
                checked={isOn}
                className="size-4 cursor-pointer accent-(--tars-mark)"
                type="checkbox"
                onChange={({target}) => onChange(target.checked)}
            />
        </label>
    );
}

const TITLE = "uppercase-look pt-3 pb-1 text-xs font-semibold text-(--tars-faint)";

/** The graph of every note, with a part of its settings. */
export function GraphDemo() {
    const [isOpen, setIsOpen] = useState(false);
    const [search, setSearch] = useState("");
    const [hasTags, setHasTags] = useState(false);
    const [hasFiles, setHasFiles] = useState(false);
    const [hasUnlinked, setHasUnlinked] = useState(true);
    const [groups, setGroups] = useState<readonly Group[]>([
        {colour: "blue", search: "folder:travel"},
    ]);
    const [display, setDisplay] = useState(DISPLAY);
    const [forces, setForces] = useState<Forces>(FORCES);
    const [opened, setOpened] = useState<string>();
    /** How many dots the time-lapse shows so far. */
    const [played, setPlayed] = useState<number>();

    const whole = useMemo(
        () => makeGraph(NOTES, FOLDERS, {groups, hasFiles, hasTags, hasUnlinked, search}),
        [groups, hasFiles, hasTags, hasUnlinked, search],
    );
    const graph = useMemo(() => {
        if (played === undefined) return whole;
        const dots = whole.dots.slice(0, played);
        const ids = new Set(dots.map(({id}) => id));

        return {dots, lines: whole.lines.filter(({from, to}) => ids.has(from) && ids.has(to))};
    }, [played, whole]);

    useEffect(() => {
        if (played === undefined) return;
        const timer = setTimeout(
            () => setPlayed(played < whole.dots.length ? played + 1 : undefined),
            PAUSE,
        );

        return () => clearTimeout(timer);
    }, [played, whole]);

    return (
        <div className="tars-paper p-2! text-[13px]">
            <div className="flex items-center gap-1 pb-1">
                <p className="flex-1 px-2 font-semibold">Graph</p>
                <DemoButton
                    aria-label={played === undefined ? "Play a time-lapse" : "Stop the time-lapse"}
                    title={played === undefined ? "Play a time-lapse" : "Stop the time-lapse"}
                    onClick={() => setPlayed(played === undefined ? 1 : undefined)}
                >
                    {played === undefined ? <CirclePlay /> : <CircleStop />}
                </DemoButton>
                <DemoButton
                    aria-expanded={isOpen}
                    aria-label="Graph settings"
                    title="Graph settings"
                    onClick={() => setIsOpen(!isOpen)}
                >
                    <Sliders />
                </DemoButton>
            </div>
            <div className={isOpen ? "grid gap-3 md:grid-cols-[1fr_210px]" : undefined}>
                <GraphView
                    display={display}
                    forces={forces}
                    graph={graph}
                    label="Graph of the notes"
                    onOpen={({kind, name}) =>
                        setOpened(
                            kind === "note"
                                ? `In Tars, this opens “${name}”.`
                                : kind === "tag"
                                  ? `The tag ${name}.`
                                  : `The file ${name}.`,
                        )
                    }
                />
                {isOpen ? (
                    <div
                        aria-label="Graph settings"
                        className="max-h-96 overflow-y-auto px-2 pb-2"
                        role="group"
                    >
                        <p className={TITLE}>Filters</p>
                        <input
                            aria-label="Show only"
                            className="db-field"
                            maxLength={40}
                            placeholder="Words, #tag or folder:name"
                            spellCheck={false}
                            value={search}
                            onChange={({target}) => setSearch(target.value)}
                        />
                        <Switch isOn={hasTags} label="Tags" onChange={setHasTags} />
                        <Switch isOn={hasFiles} label="Attachments" onChange={setHasFiles} />
                        <Switch
                            isOn={hasUnlinked}
                            label="Pages without links"
                            onChange={setHasUnlinked}
                        />
                        <p className={TITLE}>Groups</p>
                        {groups.map((group, index) => (
                            <div key={index} className="flex flex-wrap items-center gap-1 pb-2">
                                <span
                                    aria-hidden
                                    className="size-3 shrink-0 rounded-full"
                                    style={{background: `var(--tint-${group.colour})`}}
                                />
                                <input
                                    aria-label={`Group ${index + 1}`}
                                    className="db-field min-w-0 basis-40"
                                    maxLength={40}
                                    placeholder="Words, #tag or folder:name"
                                    spellCheck={false}
                                    value={group.search}
                                    onChange={({target}) =>
                                        setGroups(
                                            groups.with(index, {...group, search: target.value}),
                                        )
                                    }
                                />
                                <Pick
                                    label={`Colour of group ${index + 1}`}
                                    names={COLOURS}
                                    picked={COLOURS.find((name) => name === group.colour) ?? "red"}
                                    onPick={(colour) =>
                                        setGroups(groups.with(index, {...group, colour}))
                                    }
                                />
                                <DemoButton
                                    aria-label={`Remove group ${index + 1}`}
                                    onClick={() => setGroups(groups.toSpliced(index, 1))}
                                >
                                    <Xmark />
                                </DemoButton>
                            </div>
                        ))}
                        <DemoButton
                            disabled={groups.length >= COLOURS.length}
                            onClick={() =>
                                setGroups([
                                    ...groups,
                                    {colour: COLOURS[groups.length] ?? "red", search: ""},
                                ])
                            }
                        >
                            <Plus aria-hidden /> New group
                        </DemoButton>
                        <p className={TITLE}>Display</p>
                        <Switch
                            isOn={display.hasArrows}
                            label="Arrows"
                            onChange={(hasArrows) => setDisplay({...display, hasArrows})}
                        />
                        <Slider
                            label="Text fade"
                            max={3}
                            min={-3}
                            step={0.1}
                            value={display.textFade}
                            onChange={(textFade) => setDisplay({...display, textFade})}
                        />
                        <Slider
                            label="Dot size"
                            max={3}
                            min={0.3}
                            step={0.1}
                            value={display.dotSize}
                            onChange={(dotSize) => setDisplay({...display, dotSize})}
                        />
                        <Slider
                            label="Line thickness"
                            max={4}
                            min={0.3}
                            step={0.1}
                            value={display.lineWidth}
                            onChange={(lineWidth) => setDisplay({...display, lineWidth})}
                        />
                        <p className={TITLE}>Forces</p>
                        <Slider
                            label="Centre force"
                            max={1}
                            step={0.05}
                            value={forces.centre}
                            onChange={(centre) => setForces({...forces, centre})}
                        />
                        <Slider
                            label="Repel force"
                            max={20}
                            step={0.5}
                            value={forces.repel}
                            onChange={(repel) => setForces({...forces, repel})}
                        />
                        <Slider
                            label="Link force"
                            max={1}
                            step={0.05}
                            value={forces.link}
                            onChange={(link) => setForces({...forces, link})}
                        />
                        <Slider
                            label="Link distance"
                            max={300}
                            min={30}
                            step={10}
                            value={forces.distance}
                            onChange={(distance) => setForces({...forces, distance})}
                        />
                    </div>
                ) : null}
            </div>
            <p aria-live="polite" className="min-h-5 px-2 text-xs text-(--tars-faint)">
                {opened}
            </p>
        </div>
    );
}

const NO_GROUPS: readonly Group[] = [];

/** The graph around one note. A click on a dot goes to that note. */
export function LocalGraphDemo() {
    const [note, setNote] = useState("market");
    const [depth, setDepth] = useState(1);
    const [hasIncoming, setHasIncoming] = useState(true);
    const [hasOutgoing, setHasOutgoing] = useState(true);
    const [hasLinesBetween, setHasLinesBetween] = useState(false);
    const graph = useMemo(
        () =>
            makeGraph(NOTES, FOLDERS, {
                around: {depth, hasIncoming, hasLinesBetween, hasOutgoing, note},
                groups: NO_GROUPS,
                hasFiles: false,
                hasTags: false,
                hasUnlinked: true,
                search: "",
            }),
        [depth, hasIncoming, hasLinesBetween, hasOutgoing, note],
    );
    const open = NOTES.find(({id}) => id === note);

    return (
        <div className="tars-paper grid gap-4 p-3! text-[13px] md:grid-cols-[190px_1fr]">
            <div>
                <p className="tars-heading text-xl">{open?.title}</p>
                <p className="min-h-16 pt-1">{open?.text}</p>
                <Slider label="Depth" max={5} min={1} step={1} value={depth} onChange={setDepth} />
                <Switch isOn={hasIncoming} label="Incoming links" onChange={setHasIncoming} />
                <Switch isOn={hasOutgoing} label="Outgoing links" onChange={setHasOutgoing} />
                <Switch
                    isOn={hasLinesBetween}
                    label="Neighbour links"
                    onChange={setHasLinesBetween}
                />
            </div>
            <GraphView
                display={DISPLAY}
                forces={FORCES}
                graph={graph}
                label={`Graph around ${open?.title ?? ""}`}
                middle={note}
                onOpen={({id, kind}) => {
                    if (kind === "note") setNote(id);
                }}
            />
        </div>
    );
}
