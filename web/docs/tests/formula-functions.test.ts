import {expect, test} from "bun:test";

import {functionTables, readFunctions, readPage} from "../scripts/formula-functions";

/** The format of the tables does not matter, only what they say. */
const words = (tables: string) =>
    tables
        .split("\n")
        .filter((line) => line !== "" && !/^[|\s-]+$/.test(line))
        .map((line) => line.replaceAll(/\s+/g, " ").trim());

test("every function of the app is read", async () => {
    const functions = await readFunctions();
    const source = await Bun.file(
        `${import.meta.dir}/../../../crates/tars_data/src/formula/functions.rs`,
    ).text();

    // Counted in another way, so that a function that is written differently is not missed.
    expect(functions).toHaveLength(
        source.match(/\] (?:Once|MayMiss|Many) [A-Z]\w+\s+"/g)?.length ?? 0,
    );
    expect(functions.length).toBeGreaterThan(70);
    for (const {examples, group, name} of functions) {
        expect(group, name).not.toBe("");
        expect(examples.length, name).toBeGreaterThan(0);
    }
});

// If this fails, run `bun scripts/formula-functions.ts`.
test("the page lists the functions of the app", async () => {
    const {tables} = await readPage();

    expect(words(tables)).toEqual(words(functionTables(await readFunctions())));
});
