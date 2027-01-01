"use client";

import type {KeyboardEvent, ReactNode, RefObject} from "react";

import type {Property, Value} from "./model";

import {useId, useRef, useState} from "react";
import {Popover} from "react-aria-components";

import {DemoButton} from "@/demos/demo-button";
import {cn} from "@/utils/cn";

import {isDates, isList, optionsOf, showValue} from "./model";
import {lastDay} from "./schedule";
import {Tag} from "./values";

/** Where to go once a cell was changed. `leave` is for a click somewhere else. */
export type After = "down" | "leave" | "next" | "previous" | "stay";

interface EditorProps {
    /** What the box opens below. */
    anchor: RefObject<HTMLElement | null>;
    onChange: (value: Value | undefined) => void;
    onClose: (after: After) => void;
    property: Property;
    value: Value | undefined;
}

/** What a key that ends the editing does. */
function afterKey({key, shiftKey}: KeyboardEvent): After | undefined {
    if (key === "Escape") return "stay";
    if (key === "Tab") return shiftKey ? "previous" : "next";

    return key === "Enter" ? "down" : undefined;
}

function readText(property: Property, text: string): Value | undefined {
    if (property.type !== "number") return text.trim();
    // `€45` and `1,200` are numbers too.
    const number = Number(text.replaceAll(/[^\d.-]/g, ""));

    return text.trim() === "" || Number.isNaN(number) ? undefined : number;
}

function TextEditor({onChange, onClose, property, value}: EditorProps) {
    const isDone = useRef(false);
    const [text, setText] = useState(
        typeof value === "number" ? String(value) : showValue(property, value),
    );

    const finish = (after: After) => {
        if (isDone.current) return;
        isDone.current = true;
        onChange(readText(property, text));
        onClose(after);
    };

    return (
        <input
            autoFocus
            aria-label={property.name}
            className="absolute inset-0 z-2 w-full min-w-24 bg-(--tars-popover) px-2 text-(--tars-ink) shadow-[inset_0_0_0_2px_var(--tars-mark)] outline-none"
            inputMode={property.type === "number" ? "decimal" : undefined}
            value={text}
            onBlur={() => finish("leave")}
            onChange={({target}) => setText(target.value)}
            onFocus={({target}) => target.select()}
            onKeyDown={(event) => {
                const after = afterKey(event);

                event.stopPropagation();
                if (after === undefined) return;
                event.preventDefault();
                finish(after);
            }}
        />
    );
}

interface BoxProps extends Pick<EditorProps, "anchor" | "onClose"> {
    children: ReactNode;
    label: string;
}

/** A box below a cell. It closes when the focus leaves it. */
function Box({anchor, children, label, onClose}: BoxProps) {
    return (
        <Popover
            isNonModal
            isOpen
            aria-label={label}
            className="db-box"
            offset={2}
            placement="bottom start"
            triggerRef={anchor}
            onOpenChange={(isOpen) => {
                if (!isOpen) onClose("stay");
            }}
        >
            <div
                onBlur={({currentTarget, relatedTarget}) => {
                    if (!currentTarget.contains(relatedTarget)) onClose("leave");
                }}
                // Keys in the box are not for the table, which it is a child of for React.
                onKeyDown={(event) => event.stopPropagation()}
            >
                {children}
            </div>
        </Popover>
    );
}

function ChoiceEditor({anchor, onChange, onClose, property, value}: EditorProps) {
    const list = useId();
    const [typed, setTyped] = useState("");
    const [highlighted, setHighlighted] = useState(0);
    const isStatus = property.type === "status";
    const chosen = isList(value) ? value : typeof value === "string" ? [value] : [];
    const query = typed.trim();
    const options = optionsOf(property);
    const offered = options.filter(({name}) => name.toLowerCase().includes(query.toLowerCase()));
    const isRelation = property.type === "relation";
    const isNew =
        !isRelation &&
        query !== "" &&
        !options.some(({name}) => name.toLowerCase() === query.toLowerCase());
    const names = [...offered.map(({name}) => name), ...(isNew ? [query] : [])];

    const pick = (name: string) => {
        const isMany = property.type === "multi-select" || (isRelation && !property.one);

        if (!isMany) {
            onChange(isRelation ? [name] : name);

            return onClose("stay");
        }
        setTyped("");
        setHighlighted(0);
        onChange(
            chosen.includes(name) ? chosen.filter((other) => other !== name) : [...chosen, name],
        );
    };

    const press = (event: KeyboardEvent) => {
        const by = {ArrowDown: 1, ArrowUp: -1}[event.key];

        if (by !== undefined) {
            event.preventDefault();
            setHighlighted((highlighted + by + names.length) % Math.max(names.length, 1));

            return;
        }
        const after = afterKey(event);
        const name = names[highlighted];

        if (after === undefined) return;
        event.preventDefault();
        if (after === "down" && name !== undefined) pick(name);
        else onClose(after);
    };

    return (
        <Box anchor={anchor} label={property.name} onClose={onClose}>
            {chosen.length > 0 ? (
                <div className="flex flex-wrap gap-1 px-1 pb-1.5">
                    {options
                        .filter(({name}) => chosen.includes(name))
                        .map((option) => (
                            <button
                                key={option.name}
                                aria-label={`Remove ${option.name}`}
                                className="flex cursor-pointer items-center gap-0.5 text-(--tars-faint) hover:text-(--tars-ink)"
                                title="Remove"
                                type="button"
                                onClick={() =>
                                    onChange(chosen.filter((name) => name !== option.name))
                                }
                            >
                                <Tag isStatus={isStatus} option={option} /> ×
                            </button>
                        ))}
                </div>
            ) : null}
            <input
                autoFocus
                aria-activedescendant={names.length > 0 ? `${list}-${highlighted}` : undefined}
                aria-controls={list}
                aria-expanded
                aria-label={`Find an option of ${property.name}`}
                className="db-field"
                role="combobox"
                value={typed}
                onChange={({target}) => {
                    setTyped(target.value);
                    setHighlighted(0);
                }}
                onKeyDown={press}
            />
            <p className="px-1.5 pt-1.5 pb-1 text-xs text-(--tars-faint)">
                {isRelation ? "Link pages" : "Select an option or create one"}
            </p>
            <ul
                aria-label={property.name}
                className="max-h-44 overflow-y-auto"
                id={list}
                role="listbox"
            >
                {names.map((name, index) => {
                    const option = offered[index];

                    return (
                        <li
                            key={name}
                            aria-selected={chosen.includes(name)}
                            className={cn(
                                "flex cursor-pointer items-center gap-1.5 rounded-(--tars-radius) px-1.5 py-1 hover:bg-(--tars-hover)",
                                index === highlighted && "bg-(--tars-hover)",
                            )}
                            id={`${list}-${index}`}
                            role="option"
                            onClick={() => pick(name)}
                            // The field keeps the focus.
                            onMouseDown={(event) => event.preventDefault()}
                        >
                            {option ? null : <span className="text-(--tars-faint)">Create</span>}
                            <Tag isStatus={isStatus} option={option ?? {name, tint: "grey"}} />
                        </li>
                    );
                })}
            </ul>
        </Box>
    );
}

function DateEditor({anchor, onChange, onClose, property, value}: EditorProps) {
    const dates = isDates(value) ? value : undefined;
    const hasEnd = dates?.end !== undefined;

    return (
        <Box anchor={anchor} label={property.name} onClose={onClose}>
            <div
                className="flex w-52 flex-col gap-1.5 p-1"
                onKeyDown={(event) => {
                    if (event.key === "Escape" || event.key === "Enter") onClose("stay");
                }}
            >
                <input
                    autoFocus
                    aria-label={property.name}
                    className="db-field"
                    type="date"
                    value={dates?.start ?? ""}
                    onChange={({target}) => {
                        const start = target.value;

                        if (start === "") return onChange(undefined);
                        // The start stays before the end.
                        onChange(
                            dates?.end !== undefined && dates.end > start
                                ? {end: dates.end, start}
                                : {start},
                        );
                    }}
                />
                {dates && hasEnd ? (
                    <input
                        aria-label="End date"
                        className="db-field"
                        min={dates.start}
                        type="date"
                        value={dates.end}
                        onChange={({target}) => {
                            if (target.value >= dates.start) {
                                onChange({end: target.value, start: dates.start});
                            }
                        }}
                    />
                ) : null}
                <label className="flex items-center justify-between px-1 py-0.5">
                    End date
                    <input
                        checked={hasEnd}
                        className="ed-tick"
                        disabled={!dates}
                        type="checkbox"
                        onChange={() => {
                            if (dates) {
                                onChange(
                                    hasEnd
                                        ? {start: dates.start}
                                        : {end: lastDay(dates), start: dates.start},
                                );
                            }
                        }}
                    />
                </label>
                <DemoButton
                    className="self-start"
                    onClick={() => {
                        onChange(undefined);
                        onClose("stay");
                    }}
                >
                    Clear
                </DemoButton>
            </div>
        </Box>
    );
}

/** Changes the value of a cell. A checkbox has no editor, as a click ticks it. */
export function CellEditor(props: EditorProps) {
    switch (props.property.type) {
        case "multi-select":
        case "relation":
        case "select":
        case "status":
            return <ChoiceEditor {...props} />;
        case "date":
            return <DateEditor {...props} />;
        case "button":
        case "checkbox":
        case "formula":
        case "rollup":
            return null;
        case "email":
        case "number":
        case "text":
        case "title":
        case "url":
            return <TextEditor {...props} />;
    }
}
