"use client";

// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type * as PageTree from "fumadocs-core/page-tree";

import {usePathname} from "fumadocs-core/framework";
import {useTreeContext} from "fumadocs-ui/contexts/tree";

import {isActive} from "@/utils/urls";

import {SidebarItem, SidebarSeparator} from "./sidebar";

/** The pages and headings of the sidebar, in the order of `meta.json`. */
export function useSidebarNodes(): PageTree.Node[] {
    return useTreeContext().root.children;
}

export function SidebarNav() {
    const pathname = usePathname();

    return useSidebarNodes().map((node, index) => {
        if (node.type === "separator") {
            return <SidebarSeparator key={index}>{node.name}</SidebarSeparator>;
        }
        // `meta.json` names every page itself, so there are no folders.
        if (node.type === "folder") return null;

        return (
            <SidebarItem
                key={node.url}
                active={isActive(node.url, pathname, false)}
                href={node.url}
                icon={node.icon}
            >
                <span className="min-w-0 flex-1 truncate">{node.name}</span>
            </SidebarItem>
        );
    });
}
