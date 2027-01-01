import type {ComponentProps} from "react";

import {cn} from "@/utils/cn";

/** A button in an example, in the colours of the look. */
export function DemoButton({className, ...props}: ComponentProps<"button">) {
    return (
        <button
            className={cn(
                "inline-flex h-7 min-w-7 cursor-pointer items-center justify-center gap-1.5 rounded-(--tars-radius) px-2 text-[13px] text-(--tars-ink) hover:bg-(--tars-hover) aria-pressed:bg-(--tars-selected) [&_svg]:size-3.5",
                className,
            )}
            type="button"
            {...props}
        />
    );
}

interface ChoicesProps<Option extends string> {
    label: string;
    onPick: (option: Option) => void;
    options: readonly Option[];
    picked: Option;
}

/** A few buttons of which one is pressed. */
export function Choices<Option extends string>({
    label,
    onPick,
    options,
    picked,
}: ChoicesProps<Option>) {
    return (
        <div aria-label={label} className="flex flex-wrap gap-1" role="group">
            {options.map((option) => (
                <DemoButton
                    key={option}
                    aria-pressed={option === picked}
                    onClick={() => onPick(option)}
                >
                    {option}
                </DemoButton>
            ))}
        </div>
    );
}
