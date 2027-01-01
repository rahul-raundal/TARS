"use client";

import type {CSSProperties, ReactNode} from "react";

import type {ChartPart, Measure} from "./chart";

import {cn} from "@/utils/cn";

import {showMeasure, slicePath, ticksTo} from "./chart";

export const CHART_KINDS = ["Vertical bars", "Horizontal bars", "Line", "Donut", "Number"] as const;

export type ChartKind = (typeof CHART_KINDS)[number];

interface ChartProps {
    by: Measure;
    onPick: (part: ChartPart) => void;
    parts: readonly ChartPart[];
}

const colour = ({tint}: ChartPart): CSSProperties => ({background: `var(--tint-${tint})`});

const HEIGHT = 190;

/** The lines behind the parts, with their numbers. */
function Grid({
    by,
    children,
    top,
    ticks,
}: {
    by: Measure;
    children: ReactNode;
    ticks: readonly number[];
    top: number;
}) {
    return (
        <div className="relative ms-10" style={{height: HEIGHT}}>
            {ticks.map((tick) => (
                <div
                    key={tick}
                    className="absolute inset-x-0 border-t border-(--tars-line)"
                    style={{insetBlockEnd: (tick / top) * HEIGHT}}
                >
                    <span className="absolute -start-10 w-8 -translate-y-1/2 text-end text-[11px] text-(--tars-faint)">
                        {showMeasure(tick, by)}
                    </span>
                </div>
            ))}
            {children}
        </div>
    );
}

function Names({parts}: {parts: readonly ChartPart[]}) {
    return (
        <div aria-hidden className="ms-10 flex pt-1.5 text-center text-xs text-(--tars-faint)">
            {parts.map(({key, name}) => (
                <span key={key} className="min-w-0 flex-1 px-0.5 leading-4">
                    {name}
                </span>
            ))}
        </div>
    );
}

const labelOf = ({name, rows, text}: ChartPart) =>
    `${name}: ${text}. Show ${rows.length === 1 ? "the row" : `the ${rows.length} rows`}`;

function VerticalBars({by, onPick, parts}: ChartProps) {
    const ticks = ticksTo(Math.max(...parts.map(({value}) => value)));
    const top = ticks.at(-1) ?? 1;

    return (
        <div>
            <Grid by={by} ticks={ticks} top={top}>
                <div className="absolute inset-0 flex items-end">
                    {parts.map((part) => (
                        <button
                            key={part.key}
                            aria-label={labelOf(part)}
                            className="group/bar flex h-full min-w-0 flex-1 cursor-pointer flex-col items-center justify-end"
                            type="button"
                            onClick={() => onPick(part)}
                        >
                            <span className="pb-1 text-xs">{part.text}</span>
                            <span
                                className="w-3/5 max-w-12 rounded-t-[4px] group-hover/bar:opacity-75"
                                style={{...colour(part), height: (part.value / top) * HEIGHT}}
                            />
                        </button>
                    ))}
                </div>
            </Grid>
            <Names parts={parts} />
        </div>
    );
}

function HorizontalBars({onPick, parts}: ChartProps) {
    const top = Math.max(...parts.map(({value}) => value), 1);

    return (
        <div className="flex flex-col gap-1">
            {parts.map((part) => (
                <button
                    key={part.key}
                    aria-label={labelOf(part)}
                    className="group/bar flex h-9 cursor-pointer items-center gap-2.5 text-xs"
                    type="button"
                    onClick={() => onPick(part)}
                >
                    <span className="w-24 shrink-0 truncate text-end text-(--tars-faint)">
                        {part.name}
                    </span>
                    <span className="flex flex-1 items-center gap-2 border-s border-(--tars-line)">
                        <span
                            className="h-5 rounded-e-[4px] group-hover/bar:opacity-75"
                            style={{...colour(part), width: `${(part.value / top) * 82}%`}}
                        />
                        {part.text}
                    </span>
                </button>
            ))}
        </div>
    );
}

function Line({by, onPick, parts}: ChartProps) {
    const ticks = ticksTo(Math.max(...parts.map(({value}) => value)));
    const top = ticks.at(-1) ?? 1;
    const place = (part: ChartPart, index: number) => ({
        x: ((index + 0.5) / parts.length) * 100,
        y: 100 - (part.value / top) * 100,
    });
    const line = parts.map(place);

    return (
        <div>
            <Grid by={by} ticks={ticks} top={top}>
                <svg
                    aria-hidden
                    className="absolute inset-0 size-full overflow-visible"
                    fill="none"
                    preserveAspectRatio="none"
                    viewBox="0 0 100 100"
                >
                    <polyline
                        points={line.map(({x, y}) => `${x},${y}`).join(" ")}
                        stroke="var(--tint-blue)"
                        strokeLinejoin="round"
                        strokeWidth="2"
                        vectorEffect="non-scaling-stroke"
                    />
                </svg>
                {parts.map((part, index) => (
                    <button
                        key={part.key}
                        aria-label={labelOf(part)}
                        className="group/dot absolute grid size-8 -translate-1/2 cursor-pointer place-content-center"
                        style={{
                            insetBlockStart: `${line[index]?.y ?? 0}%`,
                            insetInlineStart: `${line[index]?.x ?? 0}%`,
                        }}
                        type="button"
                        onClick={() => onPick(part)}
                    >
                        <span className="size-2.5 rounded-full bg-(--tint-blue) ring-2 ring-(--tars-pane) group-hover/dot:scale-140" />
                        <span className="absolute inset-x-0 -top-2 text-center text-xs">
                            {part.text}
                        </span>
                    </button>
                ))}
            </Grid>
            <Names parts={parts} />
        </div>
    );
}

function Donut({by, onPick, parts}: ChartProps) {
    const total = parts.reduce((sum, {value}) => sum + value, 0);
    const before = parts.map((_, index) =>
        parts.slice(0, index).reduce((sum, {value}) => sum + value, 0),
    );

    return (
        <div className="flex flex-wrap items-center justify-center gap-x-10 gap-y-4">
            <svg className="size-48 shrink-0" viewBox="-100 -100 200 200">
                {parts
                    .filter(({value}) => value > 0)
                    .map((part) => {
                        const from = (before[parts.indexOf(part)] ?? 0) / total;

                        return (
                            <path
                                key={part.key}
                                aria-label={labelOf(part)}
                                className="cursor-pointer outline-none hover:opacity-75 focus-visible:opacity-75"
                                d={slicePath(from, from + part.value / total, 62, 96)}
                                fill={`var(--tint-${part.tint})`}
                                role="button"
                                stroke="var(--tars-pane)"
                                strokeWidth={parts.length > 1 ? 2 : 0}
                                tabIndex={0}
                                onClick={() => onPick(part)}
                                onKeyDown={({key}) => {
                                    if (key === "Enter") onPick(part);
                                }}
                            >
                                <title>{`${part.name}: ${part.text}`}</title>
                            </path>
                        );
                    })}
                <text
                    dominantBaseline="central"
                    fill="var(--tars-ink)"
                    fontSize="28"
                    fontWeight="600"
                    textAnchor="middle"
                >
                    {showMeasure(total, by)}
                </text>
            </svg>
            <ul className="flex flex-col gap-1.5">
                {parts.map((part) => (
                    <li key={part.key} className="flex items-center gap-2 text-[13px]">
                        <span className="size-2.5 rounded-full" style={colour(part)} />
                        <span className="min-w-20">{part.name}</span>
                        <span className="text-(--tars-faint)">
                            {part.text} · {Math.round((part.value / (total || 1)) * 100)}%
                        </span>
                    </li>
                ))}
            </ul>
        </div>
    );
}

/** One of the kinds of charts, or one large number. */
export function ChartView({kind, ...chart}: ChartProps & {kind: ChartKind}) {
    const total = chart.parts.reduce((sum, {value}) => sum + value, 0);

    return (
        <div className={cn("min-h-56", kind !== "Donut" && "pt-4")}>
            {chart.parts.length === 0 ? (
                <p className="text-(--tars-faint)">There is nothing to show yet.</p>
            ) : kind === "Vertical bars" ? (
                <VerticalBars {...chart} />
            ) : kind === "Horizontal bars" ? (
                <HorizontalBars {...chart} />
            ) : kind === "Line" ? (
                <Line {...chart} />
            ) : kind === "Donut" ? (
                <Donut {...chart} />
            ) : (
                <div className="grid place-content-center justify-items-center gap-1 pt-10">
                    <span className="text-5xl font-semibold">{showMeasure(total, chart.by)}</span>
                    <span className="text-(--tars-faint)">{chart.by}</span>
                </div>
            )}
        </div>
    );
}
