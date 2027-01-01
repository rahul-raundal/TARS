// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type {ReactNode} from "react";

import {cn} from "@/utils/cn";

interface DemoFrameProps {
    children: ReactNode;
    className?: string;
    /** `md` for whole examples, `sm` for cards. */
    size?: "sm" | "md";
    stageClassName?: string;
}

/** A stage with the background of the look, in a tinted frame. */
export function DemoFrame({children, className, size = "md", stageClassName}: DemoFrameProps) {
    return (
        // The corners are round around the same point: the stage and the width of the frame.
        <div
            className={cn(
                "bg-(--docs-demo)",
                size === "md" ? "rounded-[20px] p-2" : "rounded-[18px] p-1",
                className,
            )}
        >
            <div
                className={cn(
                    "tars-backdrop relative flex items-center justify-center overflow-hidden rounded-[14px] bg-background",
                    stageClassName,
                )}
            >
                {children}
            </div>
        </div>
    );
}
