import type {Look} from "@/lib/looks";

import {cn} from "@/utils/cn";

const SWATCHES: Record<Look, string> = {
    blueprint:
        "bg-[#1c46b3] bg-[linear-gradient(#ffffff55_1px,transparent_1px),linear-gradient(90deg,#ffffff55_1px,transparent_1px)] bg-size-[25%_25%]",
    classic: "bg-linear-to-b from-[#ffcf4d] to-[#f0a21a]",
    dots: "bg-[#0e0e0e] bg-[radial-gradient(circle_at_68%_32%,#d71921_16%,transparent_17%),radial-gradient(circle,#8a8a8a_22%,transparent_24%)] bg-size-[100%_100%,25%_25%]",
    engraving:
        "bg-[#0b3a88] bg-[linear-gradient(#0b3a88_52%,transparent_52%),repeating-linear-gradient(#fbedd5_0_8%,#0b3a88_8%_11%)]",
    glass: "bg-[url(/glass.png)] bg-cover",
};

/** A round picture of a look. */
export function LookSwatch({className, look}: {className?: string; look: Look}) {
    return (
        <span
            aria-hidden
            className={cn(
                "block shrink-0 rounded-full transition-shadow",
                SWATCHES[look],
                className,
            )}
        />
    );
}
