/*
 * The dots and lines of a graph, and how they find their places. The rules and the
 * forces are those of `data.rs` and `layout.rs` in `crates/tars_graph`.
 */

import type {Day} from "@/database/dates";

import type {Folder, Note} from "./sample";

// What is shown

export interface Group {
    readonly colour: string;
    readonly search: string;
}

/** What to show around one note. */
export interface Around {
    readonly depth: number;
    readonly hasIncoming: boolean;
    readonly hasLinesBetween: boolean;
    readonly hasOutgoing: boolean;
    readonly note: string;
}

export interface Shown {
    readonly around?: Around;
    readonly groups: readonly Group[];
    readonly hasFiles: boolean;
    readonly hasTags: boolean;
    /** Whether notes without links are shown. */
    readonly hasUnlinked: boolean;
    readonly search: string;
}

export interface Dot {
    readonly colour?: string | undefined;
    readonly created: Day;
    readonly id: string;
    readonly incoming: number;
    readonly kind: "file" | "note" | "tag";
    readonly name: string;
}

export interface Line {
    readonly from: string;
    readonly isBothWays: boolean;
    readonly to: string;
}

export interface Graph {
    /** The oldest first. */
    readonly dots: readonly Dot[];
    readonly lines: readonly Line[];
}

/** Whether a note fits words, with `#tag` and `folder:name` among them. */
export function fitsGraphSearch(note: Note, folders: readonly Folder[], search: string): boolean {
    const folder = folders.find(({id}) => id === note.folder)?.name.toLowerCase();
    const body = `${note.title} ${note.text}`.toLowerCase();

    return search
        .toLowerCase()
        .split(/\s+/)
        .filter(Boolean)
        .every((part) => {
            if (/^#./.test(part)) return note.tags.includes(part.slice(1));
            if (/^folder:./.test(part)) return folder === part.slice(7);

            return body.split(/[^\p{L}\p{N}]+/u).some((word) => word.startsWith(part));
        });
}

/** Walks along the lines from one dot. Says which dots it reached, and which lines to draw. */
function walk(lines: readonly Line[], around: Around) {
    const reached = new Set([around.note]);
    const used = new Set<Line>();
    let edge = [around.note];

    for (let step = 0; step < around.depth; step += 1) {
        const next: string[] = [];

        for (const dot of edge) {
            for (const line of lines) {
                if (line.from !== dot && line.to !== dot) continue;
                const isFrom = line.from === dot;
                const goesOut = isFrom || line.isBothWays;
                const comesIn = !isFrom || line.isBothWays;

                if (!((goesOut && around.hasOutgoing) || (comesIn && around.hasIncoming))) continue;
                const other = isFrom ? line.to : line.from;

                if (!reached.has(other)) {
                    reached.add(other);
                    next.push(other);
                    used.add(line);
                } else if (other === around.note) {
                    used.add(line);
                }
            }
        }
        edge = next;
    }

    return {
        lines: lines.filter(
            (line) =>
                used.has(line) ||
                (around.hasLinesBetween && reached.has(line.from) && reached.has(line.to)),
        ),
        reached,
    };
}

export function makeGraph(notes: readonly Note[], folders: readonly Folder[], shown: Shown): Graph {
    const {around, groups, hasFiles, hasTags, hasUnlinked, search} = shown;
    const dots = new Map<string, Omit<Dot, "incoming">>();
    const incoming = new Map<string, number>();
    let lines: Line[] = [];
    const fitting = notes.filter(
        (note) => note.id === around?.note || fitsGraphSearch(note, folders, search),
    );

    for (const {created, id, title, ...note} of fitting) {
        const group = groups.find(
            ({search}) =>
                search.trim() !== "" &&
                fitsGraphSearch({...note, created, id, title}, folders, search),
        );

        dots.set(id, {colour: group?.colour, created, id, kind: "note", name: title});
    }
    for (const note of notes) {
        const isShown = dots.has(note.id);
        const extra = [
            ...(hasTags ? note.tags.map((tag) => ({kind: "tag" as const, name: `#${tag}`})) : []),
            ...(hasFiles ? note.files.map(({name}) => ({kind: "file" as const, name})) : []),
        ];

        for (const {kind, name} of extra) {
            if (isShown && !dots.has(name)) {
                dots.set(name, {created: note.created, id: name, kind, name});
            }
        }
        for (const to of [...note.links, ...extra.map(({name}) => name)]) {
            // A dot is as large as all its links, also those from notes that aren't shown.
            incoming.set(to, (incoming.get(to) ?? 0) + 1);
            if (!isShown || !dots.has(to)) continue;
            const back = lines.findIndex((line) => line.from === to && line.to === note.id);
            const other = lines[back];

            if (other) lines = lines.with(back, {...other, isBothWays: true});
            else lines.push({from: note.id, isBothWays: false, to});
        }
    }
    const walked = around && walk(lines, around);
    const kept = walked?.lines ?? lines;
    const linked = new Set(kept.flatMap(({from, to}) => [from, to]));

    return {
        dots: [...dots.values()]
            .filter(({id}) => walked?.reached.has(id) ?? true)
            .filter(({id}) => hasUnlinked || linked.has(id) || id === around?.note)
            .map((dot) => ({...dot, incoming: incoming.get(dot.id) ?? 0}))
            .toSorted((a, b) => a.created.localeCompare(b.created, "en")),
        lines: kept,
    };
}

// Where it is shown

export interface Forces {
    /** 0 to 1. */
    readonly centre: number;
    readonly distance: number;
    /** 0 to 1. */
    readonly link: number;
    /** 0 to 20. */
    readonly repel: number;
}

export const FORCES: Forces = {centre: 0.5, distance: 100, link: 1, repel: 10};

export type Point = readonly [number, number];

/** How warm a graph gets when its dots or forces change. At 1, everything moves. */
export const WARM = 0.6;

const COLD = 0.001;
const COOLING = 0.0228;
/** While a dot is dragged, the others keep moving. */
const BUSY = 0.3;
const DRIFT = 0.6;
const GOLDEN_ANGLE = 2.399963;

const beside = ([x, y]: Point, index: number): Point => [
    x + Math.cos(index * GOLDEN_ANGLE) * 10,
    y + Math.sin(index * GOLDEN_ANGLE) * 10,
];

/** Moves the dots of one graph, a little in every step. */
export class Simulation {
    /** The place of each dot, by its ID. */
    private places = new Map<string, Point>();
    private speeds = new Map<string, Point>();
    private heat = 1;

    constructor(private graph: Graph) {
        this.show(graph);
    }

    /** New dots start beside one that they are linked to. */
    show(graph: Graph) {
        const old = this.places;

        this.graph = graph;
        this.speeds = new Map();
        this.places = new Map(
            graph.dots.map(({id}, index) => {
                const near = graph.lines
                    .filter(({from, to}) => from === id || to === id)
                    .map(({from, to}) => old.get(from === id ? to : from))
                    .find((place) => place !== undefined);
                const radius = 20 * Math.sqrt(index + 0.5);
                const angle = index * GOLDEN_ANGLE;

                return [
                    id,
                    old.get(id) ??
                        (near
                            ? beside(near, index)
                            : [radius * Math.cos(angle), radius * Math.sin(angle)]),
                ];
            }),
        );
        this.warmUp(WARM);
    }

    get positions(): ReadonlyMap<string, Point> {
        return new Map(this.places);
    }

    get isStill() {
        return this.heat < COLD;
    }

    warmUp(heat: number) {
        this.heat = Math.max(this.heat, heat);
    }

    step(forces: Forces, held?: {at: Point; id: string}) {
        const {dots, lines} = this.graph;
        const speeds = new Map(dots.map(({id}) => [id, [...this.speed(id)] as [number, number]]));
        const counts = new Map<string, number>();

        this.heat += ((held ? BUSY : 0) - this.heat) * COOLING;
        for (const {from, to} of lines) {
            counts.set(from, (counts.get(from) ?? 0) + 1);
            counts.set(to, (counts.get(to) ?? 0) + 1);
        }
        // Lines pull their ends together, and those with few lines move more.
        for (const [index, {from, to}] of lines.entries()) {
            const [a, b] = [speeds.get(from), speeds.get(to)];

            if (!a || !b) continue;
            const ahead = ([x, y]: Point, [dx, dy]: Point): Point => [x + dx, y + dy];
            const [start, end] = [ahead(this.place(from), a), ahead(this.place(to), b)];
            let line: Point = [end[0] - start[0], end[1] - start[1]];

            if (line[0] === 0 && line[1] === 0) line = beside([0, 0], index);
            const length = Math.hypot(...line);
            const [less, more] = [counts.get(from) ?? 1, counts.get(to) ?? 1];
            const share = less / (less + more);
            const pull =
                ((length - forces.distance) / length) *
                (this.heat / Math.min(less, more)) *
                forces.link;

            for (const axis of [0, 1] as const) {
                b[axis] -= line[axis] * pull * share;
                a[axis] += line[axis] * pull * (1 - share);
            }
        }
        // Every dot pushes every other one away.
        for (const [index, {id}] of dots.entries()) {
            const speed = speeds.get(id);

            for (const [other, {id: otherId}] of dots.entries()) {
                if (!speed || index === other) continue;
                const [at, away] = [this.place(id), this.place(otherId)];
                let line: Point = [at[0] - away[0], at[1] - away[1]];

                if (line[0] === 0 && line[1] === 0) line = [0.001 * (index - other), 0.001];
                const square = Math.max(1, line[0] ** 2 + line[1] ** 2);
                const push = (forces.repel * 30 * this.heat) / square;

                speed[0] += line[0] * push;
                speed[1] += line[1] * push;
            }
        }
        const centre = forces.centre * 0.2 * this.heat;

        for (const [id, speed] of speeds) {
            const [x, y] = this.place(id);

            speed[0] = (speed[0] - x * centre) * DRIFT;
            speed[1] = (speed[1] - y * centre) * DRIFT;
            this.places.set(id, [x + speed[0], y + speed[1]]);
        }
        this.speeds = speeds;
        if (held && this.places.has(held.id)) {
            this.places.set(held.id, held.at);
            this.speeds.set(held.id, [0, 0]);
        }
    }

    /** Moves the dots to where they come to rest. */
    settle(forces: Forces) {
        while (!this.isStill) this.step(forces);
    }

    private place(id: string): Point {
        return this.places.get(id) ?? [0, 0];
    }

    private speed(id: string): Point {
        return this.speeds.get(id) ?? [0, 0];
    }
}
