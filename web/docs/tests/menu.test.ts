import {expect, test} from "bun:test";

import {findQuery, kindOfKeys, searchMenu} from "@/editor/menu";

const labels = (query: string) => searchMenu(query).map(({label}) => label);

test("the menu finds blocks by name and by other words", () => {
    expect(labels("")).toHaveLength(11);
    expect(labels("h1")).toEqual(["Heading 1"]);
    expect(labels("todo")).toEqual(["To-do list"]);
    expect(labels("list")).toContain("Toggle list");
    expect(labels("nothing")).toEqual([]);
});

test("a / opens the menu at the start of a word", () => {
    expect(findQuery("/to", 3)).toEqual({end: 3, query: "to", start: 0});
    expect(findQuery("a /", 3)).toEqual({end: 3, query: "", start: 2});
    expect(findQuery("1/2", 3)).toBeNull();
});

test("shortcuts turn a block into a kind", () => {
    expect(kindOfKeys("Ctrl+Shift+4")).toBe("todo");
    expect(kindOfKeys("")).toBeUndefined();
});
