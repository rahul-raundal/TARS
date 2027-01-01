"use client";

import type {Property, Rows, Value} from "@/database/model";
import type {Nesting} from "@/database/nesting";
import type {Total} from "@/database/rules";
import type {Shift} from "@/database/schedule";

import {useState} from "react";

import {FORMULAS, propertyOf, splitFormula} from "@/database/formulas";
import {DatabaseFrame} from "@/database/frame";
import {Pick} from "@/database/menu";
import {isList, newRow, showValue, titleOf} from "@/database/model";
import {NESTINGS, nestRows} from "@/database/nesting";
import {totalOf} from "@/database/rules";
import {NAME, PRICE, STATUS, TRIP, properties as pick} from "@/database/sample";
import {SHIFTS, setDates} from "@/database/schedule";
import {TableView} from "@/database/table-view";
import {TimelineView} from "@/database/timeline-view";
import {useDatabase} from "@/database/use-database";
import {DemoButton} from "@/demos/demo-button";

import {Switch} from "./views";

// Trips and bookings are in one list, so that undo works for both.
const LINKED: Rows = [
    {cells: {name: "Lisbon"}, id: "lisbon"},
    {cells: {name: "Norway"}, id: "norway"},
    {cells: {name: "Night train", price: 79, trip: "lisbon"}, id: "b1"},
    {cells: {name: "Hotel by the river", price: 320, trip: "lisbon"}, id: "b2"},
    {cells: {name: "Ferry", price: 64, trip: "norway"}, id: "b3"},
    {cells: {name: "Cabin", price: 210}, id: "b4"},
];
const CALCULATE = ["Show original", "Sum", "Average", "Count all"] as const;

const optionsFrom = (rows: Rows) =>
    rows.map((row) => ({name: titleOf(row), tint: "grey"}) as const);

/** A name that no other row has, as this small relation finds rows by their name. */
function newName(rows: Rows): string {
    const taken = rows.map(titleOf);
    let count = 1;

    while (taken.includes(`Booking ${count}`)) count += 1;

    return `Booking ${count}`;
}

export function RelationsDemo() {
    const {change, onKeyDown, rows, set} = useDatabase({properties: [], rows: LINKED});
    const [how, setHow] = useState<(typeof CALCULATE)[number]>("Sum");
    const trips = rows.filter(({id}) => !id.startsWith("b") && !id.startsWith("new"));
    const bookings = rows.filter((row) => !trips.includes(row));
    const tripOf = (row: Rows[number]) => trips.find(({id}) => id === row.cells["trip"]);

    const rollup = (linked: Rows): Value | undefined => {
        if (how !== "Show original") return totalOf(how satisfies Total, PRICE, linked);

        return linked.map(({cells}) => showValue(PRICE, cells["price"])).join(", ");
    };

    const tripProperties: readonly Property[] = [
        NAME,
        {id: "bookings", name: "Bookings", options: optionsFrom(bookings), type: "relation"},
        {id: "total", name: "Price", type: "rollup"},
    ];
    const bookingProperties: readonly Property[] = [
        NAME,
        PRICE,
        {id: "trip", name: "Trip", one: true, options: optionsFrom(trips), type: "relation"},
    ];

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <div className="flex items-center justify-between gap-2">
                <p className="tars-heading text-lg">Trips</p>
                <span className="flex items-center gap-1.5 text-[13px]">
                    Calculate
                    <Pick label="Calculate" names={CALCULATE} picked={how} onPick={setHow} />
                </span>
            </div>
            <TableView
                label="Trips"
                properties={tripProperties}
                rows={trips.map((trip) => {
                    const linked = bookings.filter(({cells}) => cells["trip"] === trip.id);

                    return {
                        cells: {
                            ...trip.cells,
                            bookings: linked.length > 0 ? linked.map(titleOf) : undefined,
                            total: linked.length > 0 ? rollup(linked) : undefined,
                        },
                        id: trip.id,
                    };
                })}
                set={(ids, property, value) => {
                    if (property !== "bookings") return set(ids, property, value);
                    const titles = isList(value) ? value : [];

                    // The bookings know their trip, so that is what changes.
                    change(
                        rows.map((row) => {
                            if (!bookings.includes(row)) return row;
                            const isLinked = titles.includes(titleOf(row));
                            const was = ids.includes(String(row.cells["trip"]));

                            return isLinked === was
                                ? row
                                : {
                                      ...row,
                                      cells: {...row.cells, trip: isLinked ? ids[0] : undefined},
                                  };
                        }),
                    );
                }}
            />
            <p className="tars-heading pt-4 text-lg">Bookings</p>
            <TableView
                label="Bookings"
                properties={bookingProperties}
                rows={bookings.map((row) => {
                    const trip = tripOf(row);

                    return {...row, cells: {...row.cells, trip: trip && [titleOf(trip)]}};
                })}
                set={(ids, property, value) => {
                    if (property !== "trip") return set(ids, property, value);
                    const title = isList(value) ? value[0] : undefined;

                    set(ids, "trip", trips.find((trip) => titleOf(trip) === title)?.id);
                }}
                onAdd={() => change([...rows, newRow({name: newName(rows)})])}
            />
        </DatabaseFrame>
    );
}

export function FormulasDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: pick("name", "date", "price", "paid"),
        rows: TRIP,
    });
    const [name, setName] = useState("Each pays");
    const formula = FORMULAS.find((one) => one.name === name) ?? FORMULAS[0];

    if (!formula) return null;

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <div aria-label="Formula" className="flex flex-wrap gap-1" role="group">
                {FORMULAS.map((one) => (
                    <DemoButton
                        key={one.name}
                        aria-pressed={one === formula}
                        onClick={() => setName(one.name)}
                    >
                        {one.name}
                    </DemoButton>
                ))}
            </div>
            <pre className="overflow-x-auto rounded-(--tars-radius) bg-(--tars-fill) px-3 py-2.5 font-mono text-[13px]">
                {splitFormula(formula.source).map((piece, index) => (
                    <span
                        key={index}
                        style={{
                            color: piece.startsWith('"')
                                ? "var(--tint-green)"
                                : /^\d/.test(piece)
                                  ? "var(--tint-orange)"
                                  : /^[a-z]/i.test(piece)
                                    ? "var(--tint-purple)"
                                    : undefined,
                        }}
                    >
                        {piece}
                    </span>
                ))}
            </pre>
            <TableView
                label="Lisbon in May"
                properties={[...properties, propertyOf(formula)]}
                rows={rows.map((row) => ({
                    ...row,
                    cells: {...row.cells, formula: formula.run(row)},
                }))}
                set={set}
                onAdd={() => change([...rows, newRow()])}
            />
        </DatabaseFrame>
    );
}

const PACKING: Rows = [
    {cells: {name: "Pack the bag", status: "In progress"}, id: "bag"},
    {cells: {name: "Clothes", parent: "bag", status: "Done"}, id: "clothes"},
    {cells: {name: "Warm jacket", parent: "clothes", status: "Done"}, id: "jacket"},
    {cells: {name: "Chargers", parent: "bag", status: "Not started"}, id: "chargers"},
    {cells: {name: "Water the plants", status: "Not started"}, id: "plants"},
    {cells: {name: "Ask Sam for help", parent: "plants", status: "Done"}, id: "sam"},
];

export function SubItemsDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: [NAME, STATUS],
        rows: PACKING,
    });
    const [nesting, setNesting] = useState<Nesting>("Nested in toggle");
    const [closed, setClosed] = useState<readonly string[]>([]);
    const lines = nestRows(rows, nesting, closed);

    /** The row and everything under it. */
    const withChildren = (id: string): string[] => [
        id,
        ...rows.filter(({cells}) => cells["parent"] === id).flatMap(({id}) => withChildren(id)),
    ];

    return (
        <DatabaseFrame
            tools={<Pick label="Show" names={NESTINGS} picked={nesting} onPick={setNesting} />}
            onKeyDown={onKeyDown}
        >
            <TableView
                commandsOf={(row) => [
                    {
                        label: "Add sub-item",
                        run: () => {
                            change([...rows, newRow({parent: row.id})]);
                            setClosed(closed.filter((id) => id !== row.id));
                        },
                    },
                    {
                        label: "Delete",
                        run: () => {
                            const gone = withChildren(row.id);

                            change(rows.filter(({id}) => !gone.includes(id)));
                        },
                    },
                ]}
                label="Before we go"
                nestOf={
                    nesting === "Nested in toggle"
                        ? ({id}) => {
                              const line = lines.find(({row}) => row.id === id);

                              return {
                                  depth: line?.depth ?? 0,
                                  hasChildren: rows.some(({cells}) => cells["parent"] === id),
                                  isOpen: !closed.includes(id),
                              };
                          }
                        : undefined
                }
                properties={properties}
                rows={lines.map(({row}) => row)}
                set={set}
                onAdd={nesting === "Sub-items only" ? undefined : () => change([...rows, newRow()])}
                onToggle={({id}) =>
                    setClosed(
                        closed.includes(id) ? closed.filter((one) => one !== id) : [...closed, id],
                    )
                }
            />
        </DatabaseFrame>
    );
}

const MOVING: Rows = [
    {cells: {date: {end: "2027-05-05", start: "2027-05-03"}, name: "Paint the walls"}, id: "paint"},
    {
        cells: {
            date: {end: "2027-05-07", start: "2027-05-06"},
            name: "New floor",
            waitsFor: ["paint"],
        },
        id: "floor",
    },
    {cells: {date: {start: "2027-05-10"}, name: "Moving day", waitsFor: ["floor"]}, id: "moving"},
    {cells: {date: {end: "2027-05-13", start: "2027-05-12"}, name: "Unpack"}, id: "unpack"},
];

export function DependenciesDemo() {
    const {change, onKeyDown, rows, set} = useDatabase({properties: [NAME], rows: MOVING});
    const [how, setHow] = useState<Shift>("Shift only when dates overlap");
    const [avoidWeekends, setAvoidWeekends] = useState(true);

    return (
        <DatabaseFrame
            tools={
                <>
                    <Switch
                        isOn={avoidWeekends}
                        label="Avoid weekends"
                        onSwitch={setAvoidWeekends}
                    />
                    <Pick label="When a date changes" names={SHIFTS} picked={how} onPick={setHow} />
                </>
            }
            onKeyDown={onKeyDown}
        >
            <TimelineView
                from="2027-04-26"
                rows={rows}
                scale="2 weeks"
                onDates={(row, dates) => change(setDates(rows, row, dates, {avoidWeekends, how}))}
                onLink={(row, next) => {
                    const waitsFor = rows.find(({id}) => id === next)?.cells["waitsFor"];
                    const now = isList(waitsFor) ? waitsFor : [];

                    if (!now.includes(row)) set([next], "waitsFor", [...now, row]);
                }}
            />
        </DatabaseFrame>
    );
}
