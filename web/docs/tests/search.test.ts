import type {Query} from "@/notes/search";

import {expect, test} from "bun:test";

import {NOTES, TODAY as NEW_YEAR} from "@/notes/sample";
import {findNotes, markFound, readSearch} from "@/notes/search";

// The cases of `search_words.rs`. A Sunday.
const TODAY = "2026-12-27";

const read = (typed: string) => readSearch(typed, TODAY);

test("everyday times are understood", () => {
    const expected = {
        "Show me the notes I created last week?": ["2026-12-14", "2026-12-20"],
        "created June from last year": ["2025-06-01", "2025-06-30"],
        "created in 2025": ["2025-01-01", "2025-12-31"],
        "created in feb 2024": ["2024-02-01", "2024-02-29"],
        "created in the past two weeks": ["2026-12-14", TODAY],
        "created last 3 days": ["2026-12-25", TODAY],
        "created last monday": ["2026-12-21", "2026-12-21"],
        "created last month": ["2026-11-01", "2026-11-30"],
        "created on 5 march": ["2026-03-05", "2026-03-05"],
        "created this week": ["2026-12-21", TODAY],
        "created today": [TODAY, TODAY],
        "made yesterday": ["2026-12-26", "2026-12-26"],
        "notes created last week": ["2026-12-14", "2026-12-20"],
        "written in June": ["2026-06-01", "2026-06-30"],
    };

    for (const [typed, [first, last]] of Object.entries(expected)) {
        expect(read(typed), typed).toEqual({created: {first, last}, text: ""});
    }
});

test("times can be open", () => {
    expect(read("edited before June 2025")?.edited).toEqual({last: "2025-05-31"});
    expect(read("edited after yesterday")?.edited).toEqual({first: TODAY});
    expect(read("edited since november")?.edited).toEqual({first: "2026-11-01"});
});

test("the other words are looked for", () => {
    const found = read("garden notes modified today created in 2025");

    expect(found?.text).toBe("garden");
    expect(found?.edited && found.created).toBeDefined();
    expect(read("notes with documents about roof repair")).toEqual({
        having: "attachments",
        text: "roof repair",
    });
    expect(read("with unticked to-dos")?.having).toBe("unticked");
});

test("plain words stay a plain search", () => {
    for (const typed of [
        "",
        "garden",
        "created",
        "all notes about paint",
        "who created the world",
        "changed my mind",
        "coffee with milk",
        "locked door",
    ])
        expect(read(typed), typed).toBeUndefined();
});

test("words match from their start, in any order, and quotes keep them together", () => {
    const find = (text: string, more: Partial<Query> = {}) =>
        findNotes(NOTES, {isTitleOnly: false, order: "Best match", text, ...more}).map(
            ({note}) => note.id,
        );

    expect(find("monday sta")).toEqual(["meeting"]);
    expect(find("onday")).toEqual([]);
    expect(find('"start page"')).toContain("announcement");
    expect(find('"page start"')).toEqual([]);
    // The title counts more than the text, although the other notes are newer.
    expect(find("start")[0]).toBe("start-page");
    expect(find("start", {order: "Last edited"})[0]).toBe("meeting");
    expect(find("bread", {isTitleOnly: true})).toEqual(["bread"]);
    expect(find("bread", {folder: "recipes", isTitleOnly: false})).toEqual(["bread", "soup"]);
    // Nothing that is typed is a command.
    for (const text of ["(", "a*", "[", "\\", '"']) expect(() => find(text)).not.toThrow();
});

test("text in a PDF leads to the note that has it", () => {
    const [hit] = findNotes(NOTES, {
        isTitleOnly: false,
        order: "Best match",
        text: "reservation 4711",
    });

    expect(hit?.note.id).toBe("tickets");
    expect(hit?.file).toBe("train-tickets.pdf");
    expect(markFound("The train", "tr")).toEqual([
        {isFound: false, text: "The "},
        {isFound: true, text: "tr"},
        {isFound: false, text: "ain"},
    ]);
    expect(readSearch("notes created last week", NEW_YEAR)?.created?.first).toBe("2026-12-21");
});
