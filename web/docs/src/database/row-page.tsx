"use client";

import type {Property, Row} from "./model";
import type {SetCells} from "./use-database";

import {Xmark} from "@gravity-ui/icons";
import {useEffect, useRef, useState} from "react";

import {DemoButton} from "@/demos/demo-button";
import {cn} from "@/utils/cn";

import {CellEditor} from "./cell-editor";
import {isAutomatic, titleOf} from "./model";
import {CellValue, PropertyName} from "./values";

interface PropertyLinesProps {
    properties: readonly Property[];
    row: Row;
    set: SetCells;
}

function PropertyLine({property, row, set}: {property: Property; row: Row; set: SetCells}) {
    const value = row.cells[property.id];
    const button = useRef<HTMLDivElement>(null);
    const [isEditing, setIsEditing] = useState(false);

    return (
        <div className="flex min-h-8 items-center">
            <PropertyName className="w-28 shrink-0 text-[13px]" property={property} />
            <div ref={button} className="relative min-w-0 flex-1">
                <button
                    aria-label={`${property.name}: change`}
                    className="flex min-h-8 w-full cursor-pointer items-center rounded-(--tars-radius) px-2 text-start hover:bg-(--tars-hover)"
                    type="button"
                    onClick={() => {
                        if (property.type === "checkbox")
                            set([row.id], property.id, value !== true);
                        else setIsEditing(!isAutomatic(property));
                    }}
                >
                    {value === undefined && property.type !== "checkbox" ? (
                        <span className="text-(--tars-faint)">Empty</span>
                    ) : (
                        <CellValue property={property} value={value} />
                    )}
                </button>
                {isEditing ? (
                    <CellEditor
                        anchor={button}
                        property={property}
                        value={value}
                        onChange={(value) => set([row.id], property.id, value)}
                        onClose={(after) => {
                            setIsEditing(false);
                            if (after !== "leave") button.current?.querySelector("button")?.focus();
                        }}
                    />
                ) : null}
            </div>
        </div>
    );
}

/** The properties of a row below each other, as on its page. */
export function PropertyLines({properties, row, set}: PropertyLinesProps) {
    return properties
        .filter(({type}) => type !== "title")
        .map((property) => (
            <PropertyLine key={property.id} property={property} row={row} set={set} />
        ));
}

interface PeekProps extends PropertyLinesProps {
    /** Over the rows, instead of beside them. */
    isCentred?: boolean;
    onClose: () => void;
}

/** The page of a row, without leaving the database. */
export function Peek({isCentred = false, onClose, properties, row, set}: PeekProps) {
    const close = useRef<HTMLButtonElement>(null);

    useEffect(() => close.current?.focus(), [row.id]);

    return (
        <section
            data-peek
            aria-label={titleOf(row)}
            className={cn(
                "absolute inset-y-0 z-10 flex flex-col overflow-y-auto rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover) p-4 shadow-xl",
                isCentred ? "inset-x-0 mx-auto w-[min(440px,92%)]" : "end-0 w-[min(320px,100%)]",
            )}
            onKeyDown={(event) => {
                if (event.key === "Escape") onClose();
            }}
        >
            <DemoButton
                ref={close}
                aria-label="Close"
                className="-ms-1 self-start"
                title="Close"
                onClick={onClose}
            >
                <Xmark />
            </DemoButton>
            <input
                aria-label="Title"
                className="tars-heading w-full bg-transparent py-2 text-xl text-(--tars-ink) outline-none"
                value={String(row.cells["name"] ?? "")}
                onChange={({target}) => set([row.id], "name", target.value)}
            />
            <PropertyLines properties={properties} row={row} set={set} />
            <textarea
                aria-label="Text of the page"
                className="mt-3 min-h-24 w-full flex-1 shrink-0 resize-none border-t border-(--tars-line) bg-transparent pt-3 text-(--tars-ink) outline-none placeholder:text-(--tars-faint)"
                placeholder="Write something. It is a page like any other."
                value={String(row.cells["body"] ?? "")}
                onChange={({target}) => set([row.id], "body", target.value)}
            />
        </section>
    );
}
