"use client";

import type {DemoKey} from "@/demos/types";

import {ChevronDown} from "@gravity-ui/icons";
import {useState} from "react";

import {Keys} from "@/components/keys";
import {cn} from "@/utils/cn";

/** As many lines as are shown before the rest is asked for. */
const FIRST = 3;

/** What can be typed, pressed or clicked in an example. */
export function DemoKeys({keys}: {keys: readonly DemoKey[]}) {
    const [isOpen, setIsOpen] = useState(false);
    const canOpen = keys.length > FIRST + 1;
    const isShort = canOpen && !isOpen;

    return (
        <div className="relative rounded-b-[20px] bg-(--docs-demo) px-5 py-3 text-sm">
            <dl className={cn("grid grid-cols-[auto_1fr] items-baseline gap-x-5 gap-y-1")}>
                {(isShort ? keys.slice(0, FIRST) : keys).map(({does, ...how}, index) => (
                    <div
                        key={does}
                        className={cn(
                            "col-span-2 grid grid-cols-subgrid items-baseline py-1",
                            isShort && index === FIRST - 1 && "opacity-40",
                        )}
                    >
                        <dt className="min-w-24">
                            {"press" in how ? (
                                <Keys press={how.press} />
                            ) : "type" in how ? (
                                <code className="rounded-md bg-(--docs-code-inline) px-1.5 py-0.5 font-mono text-[13px] whitespace-pre">
                                    {how.type}
                                </code>
                            ) : (
                                <span className="text-(--docs-fg)">{how.click}</span>
                            )}
                        </dt>
                        <dd className="text-(--docs-fg-muted)">{does}</dd>
                    </div>
                ))}
            </dl>
            {canOpen ? (
                <button
                    aria-expanded={isOpen}
                    className={cn(
                        "docs-soft-pill mx-auto flex h-7 cursor-pointer items-center gap-1 rounded-full px-3 text-xs font-medium",
                        isOpen ? "mt-2" : "-mt-3",
                    )}
                    type="button"
                    onClick={() => setIsOpen(!isOpen)}
                >
                    {isOpen ? "Show fewer" : "Show all keys"}
                    <ChevronDown
                        className={cn("size-3 transition-transform", isOpen && "rotate-180")}
                    />
                </button>
            ) : null}
        </div>
    );
}
