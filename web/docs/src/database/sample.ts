/** The database that most examples show: a few days in Lisbon, from Monday 3 May 2027. */

import type {Property, Row, Rows} from "./model";

export const NAME = {id: "name", name: "Name", type: "title"} satisfies Property;

export const STATUS = {
    id: "status",
    name: "Status",
    options: [
        {group: "To-do", name: "Not started", tint: "grey"},
        {group: "In progress", name: "In progress", tint: "blue"},
        {group: "Complete", name: "Done", tint: "green"},
    ],
    type: "status",
} satisfies Property;

export const KIND = {
    id: "kind",
    name: "Kind",
    options: [
        {name: "Travel", tint: "blue"},
        {name: "Sight", tint: "purple"},
        {name: "Food", tint: "orange"},
        {name: "Hotel", tint: "brown"},
    ],
    type: "select",
} satisfies Property;

export const DATE = {id: "date", name: "Date", type: "date"} satisfies Property;
export const PRICE = {id: "price", name: "Price", type: "number", unit: "€"} satisfies Property;
export const PAID = {id: "paid", name: "Paid", type: "checkbox"} satisfies Property;

export const TRIP_PROPERTIES: readonly Property[] = [NAME, STATUS, KIND, DATE, PRICE, PAID];

/** Only the properties with these names, in the order of the database. */
export const properties = (...ids: string[]): readonly Property[] =>
    TRIP_PROPERTIES.filter(({id}) => ids.includes(id));

const trip = (id: string, name: string, cells: Row["cells"]): Row => ({
    cells: {name, ...cells},
    id,
});

export const TRIP: Rows = [
    trip("train", "Night train", {
        paid: true,
        date: {start: "2027-05-03"},
        kind: "Travel",
        price: 79,
        status: "Done",
    }),
    trip("hotel", "Hotel by the river", {
        paid: true,
        date: {end: "2027-05-07", start: "2027-05-04"},
        kind: "Hotel",
        price: 320,
        status: "Done",
    }),
    trip("tram", "Tram 28", {
        date: {start: "2027-05-05"},
        kind: "Sight",
        price: 3,
        status: "Not started",
    }),
    trip("dinner", "Dinner at the harbour", {
        paid: true,
        date: {start: "2027-05-05"},
        kind: "Food",
        price: 45,
        status: "In progress",
    }),
    trip("boat", "Boat trip", {
        date: {start: "2027-05-06"},
        kind: "Sight",
        price: 25,
        status: "In progress",
    }),
    trip("tarts", "Custard tarts", {kind: "Food", status: "Not started"}),
];
