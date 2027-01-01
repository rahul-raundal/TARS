"use client";

import type {PointerEvent, ReactNode} from "react";

import {useState} from "react";
import {createPortal} from "react-dom";

interface Drag<Item> {
    readonly item: Item;
    readonly name: string;
    /** The `data-drop` of what is under the pointer. */
    readonly over: string | undefined;
    readonly x: number;
    readonly y: number;
}

/** How far the pointer moves before it is a drag and not a click. */
const SLACK = 5;

/**
 * Drags an item to an element with `data-drop`, inside the same `data-database`.
 * A finger scrolls the page instead. What can be dragged can also be changed with a click.
 */
export function useDrag<Item>(onDrop: (item: Item, place: string) => void) {
    const [drag, setDrag] = useState<Drag<Item> | null>(null);

    const grab = (event: PointerEvent<HTMLElement>, item: Item, name: string) => {
        if (event.button !== 0 || event.pointerType === "touch") return;
        const {clientX, clientY} = event;
        const database = event.currentTarget.closest("[data-database]");
        const controller = new AbortController();
        const {signal} = controller;
        let isMoving = false;

        const find = ({clientX, clientY}: globalThis.PointerEvent) => {
            // Bars lie over the days of a calendar, so what is below counts too.
            const target = document
                .elementsFromPoint(clientX, clientY)
                .map((element) => element.closest<HTMLElement>("[data-drop]"))
                .find((element) => element && database?.contains(element));

            return target?.dataset["drop"];
        };
        const stop = () => {
            controller.abort();
            setDrag(null);
        };

        window.addEventListener(
            "pointermove",
            (event) => {
                isMoving ||= Math.hypot(event.clientX - clientX, event.clientY - clientY) > SLACK;
                if (!isMoving) return;
                setDrag({item, name, over: find(event), x: event.clientX, y: event.clientY});
            },
            {signal},
        );
        window.addEventListener(
            "pointerup",
            (event) => {
                stop();
                if (!isMoving) return;
                const place = find(event);
                // The click that follows is not meant for what is under the pointer.
                const ignore = (event: MouseEvent) => event.stopPropagation();

                window.addEventListener("click", ignore, {capture: true, once: true});
                setTimeout(() => window.removeEventListener("click", ignore, {capture: true}));
                if (place !== undefined) onDrop(item, place);
            },
            {signal},
        );
        window.addEventListener("pointercancel", stop, {signal});
    };

    const label: ReactNode =
        drag &&
        createPortal(
            <span
                className="pointer-events-none fixed z-50 max-w-52 truncate rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover) px-2.5 py-1 text-[13px] text-(--tars-ink) shadow-lg"
                style={{insetBlockStart: drag.y + 10, insetInlineStart: drag.x + 10}}
            >
                {drag.name}
            </span>,
            document.body,
        );

    return {drag, grab, label};
}
