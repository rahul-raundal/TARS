"use client";

import {SearchField} from "@heroui/react";
import {useState} from "react";

import {SHORTCUTS} from "@/lib/shortcuts";

import {Keys} from "./keys";

/** Every shortcut, which can be searched by what it does or by its keys. */
export function ShortcutList() {
    const [typed, setTyped] = useState("");
    const query = typed.trim().toLowerCase();
    const groups = SHORTCUTS.map(({shortcuts, title}) => ({
        shortcuts: shortcuts.filter(({keys, label}) =>
            `${label} ${keys.join(" ")}`.toLowerCase().includes(query),
        ),
        title,
    })).filter(({shortcuts}) => shortcuts.length > 0);

    return (
        <div className="not-prose flex flex-col gap-8">
            <SearchField
                aria-label="Search shortcuts"
                className="w-full sm:w-64"
                value={typed}
                onChange={setTyped}
            >
                <SearchField.Group className="rounded-full bg-(--docs-control) shadow-none">
                    <SearchField.SearchIcon />
                    <SearchField.Input placeholder="Search shortcuts" />
                    <SearchField.ClearButton />
                </SearchField.Group>
            </SearchField>
            {groups.map(({shortcuts, title}) => (
                <section key={title} aria-label={title}>
                    <h3 className="pb-2 text-base font-semibold">{title}</h3>
                    <dl className="text-sm">
                        {shortcuts.map(({keys, label}) => (
                            <div
                                key={label}
                                className="flex min-h-10 items-center justify-between gap-4 border-t border-(--docs-divider) py-1.5"
                            >
                                <dt>{label}</dt>
                                <dd className="flex flex-wrap justify-end gap-3">
                                    {keys.map((press) => (
                                        <Keys key={press} press={press} />
                                    ))}
                                </dd>
                            </div>
                        ))}
                    </dl>
                </section>
            ))}
            <p className="text-sm text-(--docs-fg-muted)" role="status">
                {groups.length === 0 ? `No shortcut fits “${typed}”.` : null}
            </p>
        </div>
    );
}
