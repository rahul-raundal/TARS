"use client";

import {ArrowRight} from "@gravity-ui/icons";
import {useSearchContext} from "fumadocs-ui/contexts/search";

/** Looks like a field, and opens the search, which has the real one. */
export function FooterSearch() {
    const {setOpenSearch} = useSearchContext();

    return (
        <button className="site-footer-search" type="button" onClick={() => setOpenSearch(true)}>
            <span>Search the docs</span>
            <span aria-hidden>
                <ArrowRight className="size-4" />
            </span>
        </button>
    );
}
