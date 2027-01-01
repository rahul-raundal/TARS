/** The formulas of the example, and what the app works out for them. */

import type {Property, Row} from "./model";

import {addDays, showDay, weekday} from "./dates";
import {datesOf} from "./schedule";

interface Formula {
    readonly name: string;
    readonly run: (row: Row) => number | string | undefined;
    readonly source: string;
    readonly unit?: "€";
}

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

const priceOf = ({cells}: Row): number | undefined =>
    typeof cells["price"] === "number" ? cells["price"] : undefined;

export const FORMULAS: readonly Formula[] = [
    {
        name: "Each pays",
        run: (row) => {
            const price = priceOf(row);

            return price === undefined ? undefined : Math.round((price / 4) * 100) / 100;
        },
        source: 'round(prop("Price") / 4, 2)',
        unit: "€",
    },
    {
        name: "To do",
        run: ({cells}) => (cells["paid"] === true ? "Nothing" : "Pay"),
        source: 'if(prop("Paid"), "Nothing", "Pay")',
    },
    {
        name: "Weekday",
        run: (row) => {
            const dates = datesOf(row, "date");

            return dates && DAYS[weekday(dates.start)];
        },
        source: 'formatDate(prop("Date"), "dddd")',
    },
    {
        name: "Book by",
        run: (row) => {
            const dates = datesOf(row, "date");

            return dates && showDay(addDays(dates.start, -14));
        },
        source: 'dateSubtract(dateStart(prop("Date")), 2, "weeks")',
    },
];

/** The property that shows a formula. */
export const propertyOf = ({name, unit}: Formula): Property => ({
    id: "formula",
    name,
    type: "formula",
    ...(unit && {unit}),
});

/** Names, texts and numbers of a formula, for their colours. */
export const splitFormula = (source: string): string[] =>
    source.split(/("[^"]*"|\b[a-zA-Z]+(?=\()|\b\d+\b)/).filter((piece) => piece !== "");
