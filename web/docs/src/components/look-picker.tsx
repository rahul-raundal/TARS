"use client";

import {APP_LOOKS} from "@/lib/looks";
import {useLook} from "@/lib/use-look";

import {LookSwatch} from "./look-swatch";

/** A card for each look of Tars. A click changes the whole site. */
export function LookPicker() {
    const [look, setLook] = useLook();

    return (
        <div aria-label="Look" className="not-prose my-6 grid gap-3 sm:grid-cols-2" role="group">
            {APP_LOOKS.map(({id, name, text}) => (
                <button
                    key={id}
                    aria-pressed={id === look}
                    className="flex cursor-pointer items-center gap-4 rounded-[20px] bg-(--docs-card) p-4 text-start hover:bg-(--docs-item-active) aria-pressed:ring-2 aria-pressed:ring-(--focus)"
                    type="button"
                    onClick={() => setLook(id)}
                >
                    <LookSwatch className="size-12" look={id} />
                    <span>
                        <span className="block font-medium">{name}</span>
                        <span className="block text-sm text-(--docs-fg-muted)">{text}</span>
                    </span>
                </button>
            ))}
        </div>
    );
}
