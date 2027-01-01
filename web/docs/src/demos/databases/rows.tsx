"use client";

import type {Property} from "@/database/model";
import type {Filter, Operator, Total} from "@/database/rules";

import {Plus, Xmark} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {DatabaseFrame} from "@/database/frame";
import {CommandMenu, Pick} from "@/database/menu";
import {moveRow, newRow, optionsOf} from "@/database/model";
import {PropertyLines} from "@/database/row-page";
import {
    fits,
    groupRows,
    needsValue,
    newFilter,
    operatorsOf,
    shortName,
    sortRows,
    totalOf,
    totalsOf,
    valueForNewRow,
    valueInGroup,
} from "@/database/rules";
import {
    DATE,
    KIND,
    NAME,
    PAID,
    PRICE,
    STATUS,
    TRIP,
    TRIP_PROPERTIES,
    properties as pick,
} from "@/database/sample";
import {TableView} from "@/database/table-view";
import {useDatabase} from "@/database/use-database";
import {DemoButton} from "@/demos/demo-button";

const DINNER_PROPERTIES: readonly Property[] = [
    NAME,
    {id: "notes", name: "Notes", type: "text"},
    PRICE,
    KIND,
    {
        id: "people",
        name: "People",
        options: [
            {name: "Ana", tint: "pink"},
            {name: "Ben", tint: "green"},
            {name: "Sam", tint: "yellow"},
        ],
        type: "multi-select",
    },
    STATUS,
    DATE,
    PAID,
    {id: "site", name: "Website", type: "url"},
    {id: "email", name: "Email", type: "email"},
];

export function PropertiesDemo() {
    const {onKeyDown, properties, rows, set} = useDatabase({
        properties: DINNER_PROPERTIES,
        rows: [
            {
                cells: {
                    date: {start: "2027-05-05"},
                    kind: "Food",
                    name: "Dinner at the harbour",
                    notes: "A table outside",
                    people: ["Ana", "Sam"],
                    price: 45,
                    site: "example.com/harbour",
                    status: "In progress",
                },
                id: "dinner",
            },
        ],
    });

    return (
        <DatabaseFrame title="Dinner at the harbour" onKeyDown={onKeyDown}>
            <div>
                {rows.map((row) => (
                    <PropertyLines key={row.id} properties={properties} row={row} set={set} />
                ))}
            </div>
        </DatabaseFrame>
    );
}

interface FilterLineProps {
    filter: Filter;
    onChange: (filter: Filter) => void;
    onRemove: () => void;
    properties: readonly Property[];
}

function FilterLine({filter, onChange, onRemove, properties}: FilterLineProps) {
    const property = properties.find(({id}) => id === filter.property) ?? NAME;
    const options = optionsOf(property).map(({name}) => name);
    const choices = property.type === "checkbox" ? ["Checked", "Unchecked"] : options;
    const setValue = (value: string) => onChange({...filter, value});

    return (
        <>
            <Pick
                label="Property"
                names={properties}
                picked={filter.property}
                onPick={(id) => {
                    const next = properties.find((property) => property.id === id);

                    if (next) onChange(newFilter(next));
                }}
            />
            <Pick<Operator>
                label="Comparison"
                names={operatorsOf(property)}
                picked={filter.operator}
                onPick={(operator) => onChange({...filter, operator})}
            />
            {!needsValue(filter.operator) ? null : choices.length > 0 ? (
                <Pick
                    label="Value"
                    names={[
                        ...(property.type === "checkbox" ? [] : [{id: "", name: "Options"}]),
                        ...choices,
                    ]}
                    picked={filter.value}
                    onPick={setValue}
                />
            ) : (
                <input
                    aria-label="Value"
                    className="db-field w-36"
                    placeholder="Value"
                    type={
                        property.type === "number"
                            ? "number"
                            : property.type === "date"
                              ? "date"
                              : "text"
                    }
                    value={filter.value}
                    onChange={({target}) => setValue(target.value)}
                />
            )}
            <DemoButton aria-label="Remove the filter" title="Remove" onClick={onRemove}>
                <Xmark />
            </DemoButton>
        </>
    );
}

export function FilterDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: pick("name", "kind", "date", "price"),
        rows: TRIP,
    });
    const [filters, setFilters] = useState<readonly Filter[]>([
        {operator: "is", property: "kind", value: "Food"},
    ]);
    const [isAny, setIsAny] = useState(false);
    const fitsOne = (row: (typeof rows)[number], filter: Filter) => {
        const property = properties.find(({id}) => id === filter.property);

        return !property || fits(row, property, filter);
    };
    const shown = rows.filter((row) =>
        isAny && filters.length > 0
            ? filters.some((filter) => fitsOne(row, filter))
            : filters.every((filter) => fitsOne(row, filter)),
    );

    /** The new row fits, or it would be gone at once. For "Or", one filter is enough. */
    const add = () => {
        const wanted = isAny ? filters.slice(0, 1) : filters;
        const cells = wanted.flatMap((filter) => {
            const property = properties.find(({id}) => id === filter.property);

            return property ? [[property.id, valueForNewRow(property, filter)] as const] : [];
        });

        change([...rows, newRow(Object.fromEntries(cells))]);
    };

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <div className="flex flex-col gap-1.5">
                {filters.map((filter, index) => (
                    <div key={index} className="flex flex-wrap items-center gap-1.5">
                        <span className="w-14 text-[13px] text-(--tars-faint)">
                            {index === 0 ? (
                                "Where"
                            ) : index === 1 ? (
                                <Pick
                                    label="How the filters go together"
                                    names={["And", "Or"]}
                                    picked={isAny ? "Or" : "And"}
                                    onPick={(word) => setIsAny(word === "Or")}
                                />
                            ) : isAny ? (
                                "Or"
                            ) : (
                                "And"
                            )}
                        </span>
                        <FilterLine
                            filter={filter}
                            properties={properties}
                            onChange={(next) =>
                                setFilters(filters.map((one) => (one === filter ? next : one)))
                            }
                            onRemove={() => setFilters(filters.filter((one) => one !== filter))}
                        />
                    </div>
                ))}
                <DemoButton
                    className="self-start text-(--tars-faint)"
                    onClick={() => setFilters([...filters, newFilter(NAME)])}
                >
                    <Plus /> Add filter
                </DemoButton>
            </div>
            <TableView
                label="Rows that fit"
                properties={properties}
                rows={shown}
                set={set}
                onAdd={add}
            />
            <p className="text-xs text-(--tars-faint)" role="status">
                {shown.length} of {rows.length} rows
            </p>
        </DatabaseFrame>
    );
}

const NOTHING = {id: "", name: "None"};
const CAN_GROUP = [NOTHING, STATUS, KIND, DATE, PAID];

export function SortDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: pick("name", "status", "kind", "price"),
        rows: TRIP,
    });
    const [sortBy, setSortBy] = useState("price");
    const [direction, setDirection] = useState<"Ascending" | "Descending">("Ascending");
    const [groupBy, setGroupBy] = useState("");
    const [isRefused, setIsRefused] = useState(false);
    const sorts = sortBy === "" ? [] : [{descending: direction === "Descending", property: sortBy}];
    const sorted = sortRows(rows, properties, sorts);
    const group = TRIP_PROPERTIES.find(({id}) => id === groupBy);
    const groups = group && groupRows(sorted, group).filter(({rows}) => rows.length > 0);

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 text-[13px]">
                <span className="flex items-center gap-1.5">
                    Sort
                    <Pick
                        label="Sort by"
                        names={[NOTHING, ...properties]}
                        picked={sortBy}
                        onPick={(id) => {
                            setSortBy(id);
                            setIsRefused(false);
                        }}
                    />
                    {sortBy === "" ? null : (
                        <Pick
                            label="Direction"
                            names={["Ascending", "Descending"]}
                            picked={direction}
                            onPick={setDirection}
                        />
                    )}
                </span>
                <span className="flex items-center gap-1.5">
                    Group by
                    <Pick label="Group by" names={CAN_GROUP} picked={groupBy} onPick={setGroupBy} />
                </span>
            </div>
            <TableView
                commandsOf={(row) => [
                    {
                        label: "Duplicate",
                        run: () =>
                            change(
                                rows.flatMap((one) =>
                                    one === row ? [one, newRow(one.cells)] : [one],
                                ),
                            ),
                    },
                    {label: "Delete", run: () => change(rows.filter((one) => one !== row))},
                ]}
                groups={groups}
                label="Lisbon in May"
                properties={properties}
                rows={sorted}
                set={set}
                onAdd={(to) =>
                    change([
                        ...rows,
                        newRow(group && to ? {[group.id]: valueInGroup(group, to.key)} : {}),
                    ])
                }
                onMove={(from, to) => {
                    setIsRefused(sortBy !== "");
                    if (sortBy === "") change(moveRow(rows, from, to));
                }}
            />
            <p className="min-h-4 text-xs text-(--tars-mark)" role="status">
                {isRefused ? "Remove the sorting to move rows by hand." : null}
            </p>
        </DatabaseFrame>
    );
}

export function TotalsDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: pick("name", "date", "price", "paid"),
        rows: TRIP,
    });
    const [totals, setTotals] = useState<Readonly<Record<string, Total | undefined>>>({
        name: "Count all",
        paid: "Percent checked",
        price: "Sum",
    });

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <TableView
                foot={(property) => {
                    const total = totals[property.id];

                    return (
                        <CommandMenu
                            commands={[undefined, ...totalsOf(property)].map((one) => ({
                                isOn: one === total,
                                label: one ?? "None",
                                run: () => setTotals({...totals, [property.id]: one}),
                            }))}
                            label={`Calculate ${property.name}`}
                        >
                            <Button
                                aria-label={`Calculate ${property.name}`}
                                className="flex min-h-9 w-full cursor-pointer flex-wrap items-baseline justify-end gap-x-1.5 px-2 py-1.5 hover:bg-(--tars-hover)"
                            >
                                {total ? (
                                    <>
                                        <span className="text-xs text-(--tars-faint)">
                                            {shortName(total)}
                                        </span>
                                        {totalOf(total, property, rows)}
                                    </>
                                ) : (
                                    <span className="text-xs text-(--tars-faint)">Calculate</span>
                                )}
                            </Button>
                        </CommandMenu>
                    );
                }}
                label="Lisbon in May"
                properties={properties}
                rows={rows}
                set={set}
                onAdd={() => change([...rows, newRow()])}
            />
        </DatabaseFrame>
    );
}
