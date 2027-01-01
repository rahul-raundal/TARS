import type {ComponentType, SVGProps} from "react";

import type {Option, Property, PropertyType, Value} from "./model";

import {
    ArrowUpRightFromSquare,
    At,
    Calendar,
    CircleChevronDown,
    CircleDashed,
    File,
    FontCursor,
    Function,
    Hashtag,
    Link,
    ListUl,
    Magnifier,
    SquareBars,
    SquareCheck,
    TextAlignLeft,
} from "@gravity-ui/icons";

import {cn} from "@/utils/cn";

import {isList, optionNamed, optionsOf, showValue} from "./model";

export const TYPE_ICONS: Record<PropertyType, ComponentType<SVGProps<SVGSVGElement>>> = {
    button: SquareBars,
    checkbox: SquareCheck,
    date: Calendar,
    email: At,
    formula: Function,
    "multi-select": ListUl,
    number: Hashtag,
    relation: ArrowUpRightFromSquare,
    rollup: Magnifier,
    select: CircleChevronDown,
    status: CircleDashed,
    text: TextAlignLeft,
    title: FontCursor,
    url: Link,
};

/** The name of a property behind the icon of its type. */
export function PropertyName({className, property}: {className?: string; property: Property}) {
    const Icon = TYPE_ICONS[property.type];

    return (
        <span className={cn("flex min-w-0 items-center gap-1.5 text-(--tars-faint)", className)}>
            <Icon aria-hidden className="size-3.5 shrink-0" />
            <span className="truncate">{property.name}</span>
        </span>
    );
}

/** An option of a select, or of a status, which has a dot. */
export function Tag({isStatus = false, option}: {isStatus?: boolean; option: Option}) {
    return (
        <span
            className={cn(
                "db-tag inline-flex max-w-full items-center gap-1.5 px-1.5 text-(--tars-ink)",
                isStatus ? "rounded-full px-2" : "rounded-[4px]",
            )}
            style={{"--tint": `var(--tint-${option.tint})`} as React.CSSProperties}
        >
            {isStatus ? (
                <span aria-hidden className="size-2 shrink-0 rounded-full bg-(--tint)" />
            ) : null}
            <span className="truncate">{option.name}</span>
        </span>
    );
}

/** A tick that only shows a value. The cell around it changes it. */
function Tick({isChecked}: {isChecked: boolean}) {
    return (
        <span
            aria-label={isChecked ? "Checked" : "Unchecked"}
            className="ed-tick my-0.5 shrink-0"
            data-checked={isChecked || undefined}
            role="img"
        />
    );
}

interface CellValueProps {
    property: Property;
    value: Value | undefined;
}

export function CellValue({property, value}: CellValueProps) {
    if (property.type === "checkbox") return <Tick isChecked={value === true} />;
    if (value === undefined) return null;
    if (property.type === "relation") {
        const titles = isList(value) ? value : [String(value)];

        return (
            <span className="flex min-w-0 flex-wrap gap-x-2">
                {titles.map((title, index) => (
                    <span
                        key={index}
                        className="flex min-w-0 items-center gap-1 underline decoration-(--tars-faint) underline-offset-3"
                    >
                        <File aria-hidden className="size-3.5 shrink-0 text-(--tars-faint)" />
                        <span className="truncate">{title}</span>
                    </span>
                ))}
            </span>
        );
    }
    if (optionsOf(property).length > 0) {
        const names = isList(value) ? value : [String(value)];

        return (
            <span className="flex min-w-0 flex-wrap gap-1">
                {names.map((name) => (
                    <Tag
                        key={name}
                        isStatus={property.type === "status"}
                        option={optionNamed(property, name) ?? {name, tint: "grey"}}
                    />
                ))}
            </span>
        );
    }

    return (
        <span
            className={cn(
                "block truncate",
                property.type === "title" && "font-medium",
                property.type === "url" && "underline decoration-(--tars-faint) underline-offset-3",
            )}
        >
            {showValue(property, value)}
        </span>
    );
}
