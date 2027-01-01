"use client";

import type {ReactNode} from "react";

import {
    Bars,
    BranchesRight,
    FilePlus,
    Magnifier,
    Moon,
    Paperclip,
    PencilToSquare,
    Plus,
    Printer,
} from "@gravity-ui/icons";
import {useState} from "react";

import {Pick} from "@/database/menu";
import {Choices} from "@/demos/demo-button";
import {groupNotes} from "@/notes/organise";
import {Heading} from "@/notes/rows";
import {NOTES, TODAY} from "@/notes/sample";

const SECTIONS = ["General", "Toolbar"] as const;
const SIZES = ["12", "14", "15", "16", "18", "20", "24"] as const;
const BUTTONS = [
    {Icon: Bars, name: "List or gallery"},
    {Icon: Paperclip, name: "Attachments"},
    {Icon: BranchesRight, name: "Graph around this note"},
    {Icon: Moon, name: "Light or dark"},
    {Icon: Printer, name: "Print"},
    {Icon: Plus, name: "New tab"},
    {Icon: Magnifier, name: "Search"},
    {Icon: PencilToSquare, name: "New note"},
    {Icon: FilePlus, name: "New note from a template"},
];
const UNUSUAL = new Set(["Light or dark", "Print", "New tab"]);
const TO_DOS = ["Passport", "Charger", "Rain jacket"];

function Line({children, label}: {children: ReactNode; label: string}) {
    return (
        <label className="flex min-h-9 cursor-pointer items-center justify-between gap-3 border-b border-(--tars-line) py-1">
            {label}
            {children}
        </label>
    );
}

interface SwitchProps {
    isOn: boolean;
    label: string;
    onChange: (isOn: boolean) => void;
}

const Switch = ({isOn, label, onChange}: SwitchProps) => (
    <Line label={label}>
        <input
            checked={isOn}
            className="size-4 shrink-0 cursor-pointer accent-(--tars-mark)"
            type="checkbox"
            onChange={({target}) => onChange(target.checked)}
        />
    </Line>
);

/** A few of the settings, and what they change. */
export function SettingsDemo() {
    const [section, setSection] = useState<(typeof SECTIONS)[number]>("General");
    const [size, setSize] = useState<(typeof SIZES)[number]>("15");
    const [isMoving, setIsMoving] = useState(false);
    const [isGrouped, setIsGrouped] = useState(true);
    const [buttons, setButtons] = useState<ReadonlySet<string>>(
        new Set(BUTTONS.map(({name}) => name).filter((name) => !UNUSUAL.has(name))),
    );
    /** In the order that they were ticked. */
    const [ticked, setTicked] = useState<readonly string[]>(["Passport"]);

    const notes = NOTES.slice(0, 4);
    const groups = groupNotes(notes, {isByDate: isGrouped, order: "Date Edited", today: TODAY});
    const toDos = isMoving
        ? [...TO_DOS.filter((name) => !ticked.includes(name)), ...ticked]
        : TO_DOS;

    return (
        <div className="tars-paper grid gap-5 p-3! text-[13px] md:grid-cols-2">
            <div className="md:min-h-88">
                <Choices label="Section" options={SECTIONS} picked={section} onPick={setSection} />
                <div className="pt-2">
                    {section === "General" ? (
                        <>
                            <Line label="Text size of notes">
                                <Pick
                                    label="Text size of notes"
                                    names={SIZES}
                                    picked={size}
                                    onPick={setSize}
                                />
                            </Line>
                            <Switch
                                isOn={isMoving}
                                label="Move ticked to-dos to the bottom"
                                onChange={setIsMoving}
                            />
                            <Switch
                                isOn={isGrouped}
                                label="Group the list of notes by date"
                                onChange={setIsGrouped}
                            />
                        </>
                    ) : (
                        BUTTONS.map(({name}) => (
                            <Switch
                                key={name}
                                isOn={buttons.has(name)}
                                label={name}
                                onChange={() =>
                                    setButtons(buttons.symmetricDifference(new Set([name])))
                                }
                            />
                        ))
                    )}
                </div>
            </div>
            <div
                aria-label="What changes"
                className="self-start overflow-hidden rounded-(--tars-radius) border border-(--tars-line)"
                role="group"
            >
                <div className="flex h-8 items-center justify-end gap-2.5 border-b border-(--tars-line) px-2.5">
                    {BUTTONS.filter(({name}) => buttons.has(name)).map(({Icon, name}) => (
                        <Icon key={name} aria-label={name} className="size-3.5" />
                    ))}
                </div>
                <div className="grid grid-cols-[110px_1fr]">
                    <div className="border-e border-(--tars-line) p-1 text-xs">
                        {groups.map(({name, notes}) => (
                            <div key={name}>
                                {name === undefined ? null : <Heading>{name}</Heading>}
                                {notes.map(({id, title}) => (
                                    <p key={id} className="truncate px-2.5 py-1">
                                        {title}
                                    </p>
                                ))}
                            </div>
                        ))}
                    </div>
                    <div className="p-3" style={{fontSize: Number(size), lineHeight: 1.5}}>
                        <p className="tars-heading text-[1.5em]">Packing</p>
                        {toDos.map((name) => (
                            <label key={name} className="flex cursor-pointer items-center gap-2">
                                <input
                                    checked={ticked.includes(name)}
                                    className="size-[0.95em] shrink-0 cursor-pointer accent-(--tars-mark)"
                                    type="checkbox"
                                    onChange={({target}) =>
                                        setTicked(
                                            target.checked
                                                ? [...ticked, name]
                                                : ticked.filter((other) => other !== name),
                                        )
                                    }
                                />
                                {name}
                            </label>
                        ))}
                    </div>
                </div>
            </div>
        </div>
    );
}
