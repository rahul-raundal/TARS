// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type {BlockInfo} from "./catalog";

import Link from "next/link";

import {DemoFrame} from "@/components/demo/demo-frame";

/** A card with a small picture of a block. */
export function BlockTile({block: {Picture, page, title}}: {block: BlockInfo}) {
    return (
        <Link
            className="group flex flex-col gap-[9px] rounded-[18px] no-underline"
            href={`/docs/blocks/${page}`}
        >
            <DemoFrame
                className="transition-opacity duration-150 group-hover:opacity-85"
                size="sm"
                stageClassName="h-[168px]"
            >
                <div inert aria-hidden className="tars-paper w-[200px] text-sm">
                    <Picture />
                </div>
            </DemoFrame>
            <span className="ps-1 text-sm font-medium text-(--docs-fg)">{title}</span>
        </Link>
    );
}
