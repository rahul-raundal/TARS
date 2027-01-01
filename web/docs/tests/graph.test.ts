import type {Around, Shown} from "@/notes/graph";

import {expect, test} from "bun:test";

import {FORCES, Simulation, fitsGraphSearch, makeGraph} from "@/notes/graph";
import {FOLDERS, NOTES} from "@/notes/sample";

const ALL: Shown = {groups: [], hasFiles: false, hasTags: false, hasUnlinked: true, search: ""};

const graph = (shown: Partial<Shown> = {}) => makeGraph(NOTES, FOLDERS, {...ALL, ...shown});
const names = (shown: Partial<Shown>) =>
    graph(shown)
        .dots.map(({id}) => id)
        .toSorted();

test("every note has a dot, and links make it larger", () => {
    const {dots, lines} = graph();

    expect(dots).toHaveLength(NOTES.length);
    expect(dots[0]?.id).toBe("garden");
    expect(dots.find(({id}) => id === "tickets")?.incoming).toBe(2);
    expect(lines).toHaveLength(NOTES.flatMap(({links}) => links).length);
});

test("a graph can be narrowed down", () => {
    expect(names({hasUnlinked: false})).not.toContain("bike");
    expect(names({search: "#trip"})).toEqual(["market", "packing", "tickets", "trip-plan"]);
    expect(names({search: "folder:recipes roast"})).toEqual(["soup"]);
    expect(names({hasTags: true})).toContain("#trip");
    expect(names({hasFiles: true, search: "#trip"})).toContain("train-tickets.pdf");
    const note = NOTES.find(({id}) => id === "soup");

    expect(note && fitsGraphSearch(note, FOLDERS, "oast")).toBe(false);
});

test("the graph around a note goes as far as it is told", () => {
    const around: Around = {
        depth: 1,
        hasIncoming: true,
        hasLinesBetween: false,
        hasOutgoing: true,
        note: "market",
    };
    const find = (change: Partial<Around> = {}) => names({around: {...around, ...change}});

    expect(find()).toEqual(["market", "soup", "trip-plan"]);
    expect(find({hasOutgoing: false})).toEqual(["market", "trip-plan"]);
    expect(find({depth: 2})).toEqual([
        "bread",
        "market",
        "packing",
        "soup",
        "tickets",
        "trip-plan",
    ]);
    const lines = (hasLinesBetween: boolean) =>
        graph({around: {...around, depth: 2, hasLinesBetween}}).lines.length;

    expect(lines(true)).toBe(lines(false) + 1);
});

test("linked dots end up closer than others", () => {
    const shown = graph({hasUnlinked: false});
    const simulation = new Simulation(shown);

    simulation.settle(FORCES);
    const {positions} = simulation;
    const distance = (a: string, b: string) => {
        const [start = [0, 0], end = [0, 0]] = [positions.get(a), positions.get(b)];

        return Math.hypot(start[0] - end[0], start[1] - end[1]);
    };

    for (const {from, to} of shown.lines) {
        expect(distance(from, to)).toBeGreaterThan(50);
        expect(distance(from, to)).toBeLessThan(200);
    }
    expect(distance("trip-plan", "packing")).toBeLessThan(distance("trip-plan", "bread"));
});
