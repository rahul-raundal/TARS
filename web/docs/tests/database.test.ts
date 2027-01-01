import type {Row, Rows} from "@/database/model";
import type {Operator, Total} from "@/database/rules";

import {describe, expect, test} from "bun:test";

import {chartParts, slicePath, ticksTo} from "@/database/chart";
import {addMonths, weekday, weeksOfMonth} from "@/database/dates";
import {FORMULAS} from "@/database/formulas";
import {moveRow} from "@/database/model";
import {nestRows} from "@/database/nesting";
import {fits, groupRows, sortRows, totalOf, valueForNewRow, valueInGroup} from "@/database/rules";
import {DATE, KIND, NAME, PAID, PRICE, STATUS, TRIP, TRIP_PROPERTIES} from "@/database/sample";
import {lanesOf, moveDates, resizeDates, setDates} from "@/database/schedule";

const ids = (rows: Rows) => rows.map(({id}) => id);
const named = (id: string): Row => {
    const row = TRIP.find((row) => row.id === id);

    if (!row) throw new Error(`There is no ${id}`);

    return row;
};

describe("filters", () => {
    const found = (
        property: typeof DATE | typeof KIND | typeof PRICE,
        operator: Operator,
        value: string,
    ) => ids(TRIP.filter((row) => fits(row, property, {operator, property: property.id, value})));

    test("compare by the type of the property", () => {
        expect(found(KIND, "is", "Food")).toEqual(["dinner", "tarts"]);
        expect(found(PRICE, ">", "45")).toEqual(["train", "hotel"]);
        expect(found(DATE, "is before", "2027-05-05")).toEqual(["train", "hotel"]);
        expect(found(PRICE, "is empty", "")).toEqual(["tarts"]);
    });

    test("do nothing until they have a value", () => {
        expect(found(KIND, "is", "")).toHaveLength(TRIP.length);
        expect(found(PRICE, ">", "")).toHaveLength(TRIP.length);
    });

    test("give a new row their value, so that it fits", () => {
        const filter = {operator: "is", property: "kind", value: "Food"} as const;
        const kind = valueForNewRow(KIND, filter);

        expect(kind).toBe("Food");
        expect(fits({cells: {kind: kind ?? ""}, id: "new"}, KIND, filter)).toBe(true);
    });
});

describe("order", () => {
    test("rows without a value come last in both directions", () => {
        const sorted = (descending: boolean) =>
            ids(sortRows(TRIP, TRIP_PROPERTIES, [{descending, property: "price"}]));

        expect(sorted(false)).toEqual(["tram", "boat", "dinner", "train", "hotel", "tarts"]);
        expect(sorted(true)).toEqual(["hotel", "train", "dinner", "boat", "tram", "tarts"]);
    });

    test("options are in the order of their list", () => {
        const sorted = sortRows(TRIP, TRIP_PROPERTIES, [{descending: false, property: "status"}]);

        expect(ids(sorted)).toEqual(["tram", "tarts", "dinner", "boat", "train", "hotel"]);
    });

    test("a row is moved to the place of another", () => {
        expect(ids(moveRow(TRIP, "train", "tarts")).sort()).toEqual(ids(TRIP).sort());
        expect(ids(moveRow(TRIP, "tarts", "train"))[0]).toBe("tarts");
        expect(ids(moveRow(TRIP, "train", "tarts")).at(-1)).toBe("train");
    });
});

test("groups have every row once, and their value puts a row in them", () => {
    for (const property of [STATUS, KIND, DATE, PAID]) {
        const groups = groupRows(TRIP, property);

        expect(groups.flatMap(({rows}) => ids(rows)).sort(), property.name).toEqual(
            ids(TRIP).sort(),
        );
        for (const {key, rows} of groups.filter(({rows}) => rows.length > 0)) {
            const value = valueInGroup(property, key);
            const moved = groupRows(
                [{cells: value === undefined ? {} : {[property.id]: value}, id: "a"}],
                property,
            );

            expect(
                moved.find((group) => group.rows.length > 0)?.key,
                `${property.name} ${key}`,
            ).toBe(key);
            expect(rows.length).toBeGreaterThan(0);
        }
    }
});

test("totals leave out empty cells", () => {
    const total = (name: Total, property: (typeof TRIP_PROPERTIES)[number]) =>
        totalOf(name, property, TRIP);

    expect(total("Count all", NAME)).toBe("6");
    expect(total("Count empty", PRICE)).toBe("1");
    expect(total("Sum", PRICE)).toBe("€472");
    expect(total("Average", PRICE)).toBe("€94.40");
    expect(total("Median", PRICE)).toBe("€45");
    expect(total("Range", PRICE)).toBe("€317");
    expect(total("Percent checked", PAID)).toBe("50%");
    expect(total("Count unique values", KIND)).toBe("4");
});

describe("dates", () => {
    test("a month has whole weeks that start on Monday", () => {
        const weeks = weeksOfMonth("2027-05-17");

        expect(weeks[0]).toBe("2027-04-26");
        expect(weeks.at(-1)).toBe("2027-05-31");
        expect(weeks.every((day) => weekday(day) === 0)).toBe(true);
        expect(addMonths("2027-12-15", 1).slice(0, 7)).toBe("2028-01");
    });

    test("entries on the same day are below each other", () => {
        const lanes = lanesOf("2027-05-03", TRIP, "date");
        const lane = (id: string) => lanes.find(({row}) => row.id === id);

        expect(lane("hotel")).toMatchObject({first: 1, last: 4});
        expect(new Set(["hotel", "tram", "dinner"].map((id) => lane(id)?.lane)).size).toBe(3);
        expect(lane("tarts")).toBeUndefined();
    });

    test("moving keeps the length, and an edge can't cross the other", () => {
        const dates = {end: "2027-05-07", start: "2027-05-04"};

        expect(moveDates(dates, 30)).toEqual({end: "2027-06-06", start: "2027-06-03"});
        expect(resizeDates(dates, "end", 2)).toEqual({end: "2027-05-09", start: "2027-05-04"});
        const crossed = resizeDates(dates, "end", -9);

        expect((crossed.end ?? crossed.start) >= crossed.start).toBe(true);
    });

    describe("of rows that wait", () => {
        const rows: Rows = [
            {cells: {date: {end: "2027-05-05", start: "2027-05-03"}}, id: "a"},
            {cells: {date: {end: "2027-05-07", start: "2027-05-06"}, waitsFor: ["a"]}, id: "b"},
            {cells: {date: {start: "2027-05-10"}, waitsFor: ["b"]}, id: "c"},
            {cells: {date: {start: "2027-05-06"}}, id: "other"},
        ];
        const later = {end: "2027-05-07", start: "2027-05-05"};
        const after = (how: Parameters<typeof setDates>[3]["how"], avoidWeekends = false) =>
            setDates(rows, "a", later, {avoidWeekends, how}).map(({cells}) => cells["date"]);

        test("move only as far as they have to", () => {
            expect(after("Shift only when dates overlap")).toEqual([
                later,
                {end: "2027-05-09", start: "2027-05-08"},
                {start: "2027-05-10"},
                {start: "2027-05-06"},
            ]);
        });

        test("or by the same days", () => {
            expect(after("Shift & maintain time between items").slice(1)).toEqual([
                {end: "2027-05-09", start: "2027-05-08"},
                {start: "2027-05-12"},
                {start: "2027-05-06"},
            ]);
        });

        test("or not at all", () => {
            expect(after("Do not automatically shift").slice(1)).toEqual(
                rows.slice(1).map(({cells}) => cells["date"]),
            );
        });

        test("can leave out weekends", () => {
            const [, b] = after("Shift only when dates overlap", true);

            expect(b).toEqual({end: "2027-05-11", start: "2027-05-10"});
        });

        test("end even if they wait for each other", () => {
            const circle: Rows = [
                {cells: {date: {start: "2027-05-03"}, waitsFor: ["b"]}, id: "a"},
                {cells: {date: {start: "2027-05-04"}, waitsFor: ["a"]}, id: "b"},
            ];
            const options = {avoidWeekends: false, how: "Shift only when dates overlap"} as const;

            expect(setDates(circle, "a", {start: "2027-05-05"}, options)).toHaveLength(2);
        });
    });
});

test("only closed rows hide what is under them", () => {
    const rows: Rows = [
        {cells: {}, id: "a"},
        {cells: {parent: "a"}, id: "b"},
        {cells: {parent: "b"}, id: "c"},
        {cells: {}, id: "d"},
    ];
    const shown = (...rest: [Parameters<typeof nestRows>[1], string[]]) =>
        nestRows(rows, ...rest).map(({depth, row}) => `${depth}${row.id}`);

    expect(shown("Nested in toggle", [])).toEqual(["0a", "1b", "2c", "0d"]);
    expect(shown("Nested in toggle", ["b"])).toEqual(["0a", "1b", "0d"]);
    expect(shown("Flattened list", ["a"])).toHaveLength(4);
    expect(shown("Parents only", [])).toEqual(["0a", "0d"]);
    expect(shown("Sub-items only", [])).toEqual(["0b", "0c"]);
});

test("formulas follow the cells they use", () => {
    const results = (id: string) => FORMULAS.map(({run}) => run(named(id)));

    expect(results("train")).toEqual([19.75, "Nothing", "Monday", "19 April 2027"]);
    expect(results("tarts")).toEqual([undefined, "Pay", undefined, undefined]);
});

test("a chart has a part for every group with rows", () => {
    const parts = chartParts(TRIP, KIND, "Sum of Price");

    expect(parts.map(({name, text}) => `${name} ${text}`)).toEqual([
        "Travel €79",
        "Sight €28",
        "Food €45",
        "Hotel €320",
    ]);
    expect(ticksTo(320)).toEqual([0, 100, 200, 300, 400]);
    expect(ticksTo(2)).toEqual([0, 1, 2]);
    expect(ticksTo(0)[0]).toBe(0);
    // One part is still a ring.
    expect(slicePath(0, 1, 1, 2)).not.toContain("NaN");
});
