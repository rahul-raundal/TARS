/** What a chart shows, and the shapes of its parts. */

import type {Property, Rows, Tint} from "./model";

import {showNumber} from "./model";
import {groupRows} from "./rules";

export interface ChartPart {
    readonly key: string;
    readonly name: string;
    readonly rows: Rows;
    /** What it is called next to the chart, such as `€45`. */
    readonly text: string;
    readonly tint: Tint;
    readonly value: number;
}

export const MEASURES = ["Count all", "Sum of Price"] as const;

export type Measure = (typeof MEASURES)[number];

export const measure = (rows: Rows, by: Measure): number =>
    by === "Count all"
        ? rows.length
        : rows.reduce((sum, {cells}) => sum + Number(cells["price"] ?? 0), 0);

export const showMeasure = (value: number, by: Measure): string =>
    showNumber(value, by === "Count all" ? undefined : "€");

/** The groups that have rows, each with the colour of its option. */
export const chartParts = (rows: Rows, property: Property, by: Measure): ChartPart[] =>
    groupRows(rows, property)
        .filter(({rows}) => rows.length > 0)
        .map(({key, name, option, rows}) => {
            const value = measure(rows, by);

            return {
                key,
                name,
                rows,
                text: showMeasure(value, by),
                // Bars for dates all mean the same, so they have one colour.
                tint: option?.tint ?? (property.type === "date" ? "blue" : "grey"),
                value,
            };
        });

/** Round numbers from 0 to at least `most`, for the lines behind a chart. */
export function ticksTo(most: number): number[] {
    const size = 10 ** Math.floor(Math.log10(Math.max(most, 1)));
    const step =
        [0.5, 1, 2, 5, 10].map((step) => step * size).find((step) => most / step <= 4) ?? size;
    const whole = Math.max(step, 1);

    return Array.from({length: Math.ceil(most / whole) + 1}, (_, index) => index * whole);
}

const point = (share: number, radius: number) => {
    const angle = share * 2 * Math.PI - Math.PI / 2;

    return `${(Math.cos(angle) * radius).toFixed(2)} ${(Math.sin(angle) * radius).toFixed(2)}`;
};

/** A part of a ring around 0, from one share of the whole to another. */
export function slicePath(from: number, to: number, inner: number, outer: number): string {
    // A whole ring would start where it ends, and nothing would be drawn.
    const end = Math.min(to, from + 0.9999);
    const isLong = end - from > 0.5 ? 1 : 0;

    return [
        `M${point(from, outer)}`,
        `A${outer} ${outer} 0 ${isLong} 1 ${point(end, outer)}`,
        `L${point(end, inner)}`,
        `A${inner} ${inner} 0 ${isLong} 0 ${point(from, inner)}Z`,
    ].join("");
}
