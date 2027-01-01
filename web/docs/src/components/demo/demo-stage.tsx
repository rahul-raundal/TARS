"use client";

import type {ReactNode} from "react";

import {ArrowRotateLeft} from "@gravity-ui/icons";
import {useState} from "react";

import {Keys} from "@/components/keys";
import {cn} from "@/utils/cn";

/** Shows an example, and can put it back to how it was. */
export function DemoStage({children, wide = false}: {children: ReactNode; wide?: boolean}) {
    const [round, setRound] = useState(0);

    return (
        <div className="group/stage flex w-full justify-center p-4 py-12 sm:p-12">
            <div key={round} className={cn("w-full", wide ? "max-w-[720px]" : "max-w-[460px]")}>
                {children}
            </div>
            <button
                aria-label="Start again"
                className="absolute end-3 top-3 inline-flex size-8 cursor-pointer items-center justify-center rounded-full bg-(--docs-demo) text-(--docs-fg-muted) hover:bg-(--docs-control) hover:text-(--docs-fg)"
                title="Start again"
                type="button"
                onClick={() => setRound(round + 1)}
            >
                <ArrowRotateLeft className="size-4" />
            </button>
            <p className="pointer-events-none absolute end-3 bottom-2 hidden rounded-full bg-(--docs-demo) px-2.5 py-1 text-xs text-(--docs-fg-muted) group-has-[:is(textarea:focus,[data-takes-tab]:focus-within)]/stage:block">
                <Keys press="Esc" /> then <Keys press="Tab" /> leaves the example
            </p>
        </div>
    );
}
