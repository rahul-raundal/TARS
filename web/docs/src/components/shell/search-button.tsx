"use client";

import {Magnifier} from "@gravity-ui/icons";
import {useSearchContext} from "fumadocs-ui/contexts/search";

import {cn} from "@/utils/cn";

/** Opens the search, as Ctrl+K does. */
export function SearchButton({showKeys = false}: {showKeys?: boolean}) {
    const {setOpenSearch} = useSearchContext();

    return (
        <button
            aria-label="Search"
            className={cn(
                "docs-pill docs-pill-segment inline-flex h-8 cursor-pointer items-center justify-center gap-2 text-xs font-medium [&_svg]:size-4",
                showKeys ? "px-3" : "w-8",
            )}
            type="button"
            onClick={() => setOpenSearch(true)}
        >
            <Magnifier />
            {showKeys ? (
                <>
                    <span>Search</span>
                    <kbd className="font-sans text-(--docs-fg-faint)">Ctrl K</kbd>
                </>
            ) : null}
        </button>
    );
}
