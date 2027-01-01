"use client";

// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import {SearchField} from "@heroui/react";
import {useState} from "react";

import {BlockTile} from "./block-tile";
import {CATALOG} from "./catalog";

/** All blocks as cards, which can be filtered by name. */
export function BlockGallery() {
    const [typed, setTyped] = useState("");
    const query = typed.trim().toLowerCase();
    const groups = CATALOG.map((group) => ({
        ...group,
        blocks: group.blocks.filter(({title, words}) =>
            `${title} ${words}`.toLowerCase().includes(query),
        ),
    })).filter(({blocks}) => blocks.length > 0);

    return (
        <div className="not-prose">
            <SearchField
                aria-label="Filter blocks"
                className="w-full sm:w-64"
                value={typed}
                onChange={setTyped}
            >
                <SearchField.Group className="rounded-full bg-(--docs-control) shadow-none">
                    <SearchField.SearchIcon />
                    <SearchField.Input placeholder="Filter blocks" />
                    <SearchField.ClearButton />
                </SearchField.Group>
            </SearchField>
            {groups.map(({blocks, id, title}) => (
                <section key={id} aria-labelledby={id} className="flex flex-col gap-4 pt-10">
                    <h2
                        className="docs-title scroll-m-28 text-xl leading-7 font-semibold tracking-[-0.015em]"
                        id={id}
                    >
                        {title}
                    </h2>
                    <div className="grid grid-cols-1 gap-x-4 gap-y-8 sm:grid-cols-2 lg:grid-cols-3">
                        {blocks.map((block) => (
                            <BlockTile key={block.page} block={block} />
                        ))}
                    </div>
                </section>
            ))}
            <p className="pt-10 text-sm text-(--docs-fg-muted)" role="status">
                {groups.length === 0 ? `No block fits “${typed}”.` : null}
            </p>
        </div>
    );
}
