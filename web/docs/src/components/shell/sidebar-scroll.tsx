"use client";

// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import {usePathname} from "fumadocs-core/framework";
import {useLayoutEffect} from "react";

import {useMounted} from "@/lib/use-mounted";

/** Scrolls the sidebar to the link of this page. It also runs as a script, so it uses nothing else. */
function showCurrentLink() {
    const viewport = document.querySelector("#nd-sidebar [data-docs-sidebar-viewport]");
    const link = viewport?.querySelector('a[data-active="true"]');

    if (!viewport || !link) return;

    const box = viewport.getBoundingClientRect();
    const rect = link.getBoundingClientRect();

    if (rect.top >= box.top && rect.bottom <= box.bottom) return;
    viewport.scrollTop += rect.top - box.top - (box.height - rect.height) / 2;
}

/** Keeps the link of this page in view. Goes after the sidebar. */
export function SidebarScroll() {
    const isMounted = useMounted();
    const pathname = usePathname();

    useLayoutEffect(showCurrentLink, [pathname]);

    // The first page is painted before React starts, so a script does it there.
    // React never runs scripts that it adds itself, and warns about them.
    if (isMounted) return null;

    return (
        <script
            suppressHydrationWarning
            dangerouslySetInnerHTML={{__html: `(${showCurrentLink.toString()})()`}}
        />
    );
}
