import type {Rule} from "@/notes/organise";
import type {Note} from "@/notes/sample";

import {expect, test} from "bun:test";

import {
    NO_TAGS,
    clickTag,
    daysOf,
    fitsRules,
    fitsTags,
    groupNotes,
    groupOf,
    isInside,
    showEdited,
    sortNotes,
} from "@/notes/organise";
import {FOLDERS, NOTES, TODAY} from "@/notes/sample";

const NOTE: Note = {
    created: "2020-01-01",
    edited: "2026-12-20",
    files: [],
    id: "a",
    links: [],
    tags: ["work"],
    text: "",
    time: "08:00",
    title: "A",
};

test("dates fall in the expected group", () => {
    const today = "2026-12-25";
    const expected = {
        "2025-12-31": "2025",
        "2026-11-24": "November",
        "2026-11-25": "Previous 30 Days",
        "2026-12-18": "Previous 7 Days",
        "2026-12-24": "Yesterday",
        "2026-12-25": "Today",
        "2026-12-26": "Today",
    };

    for (const [day, group] of Object.entries(expected)) expect(groupOf(day, today)).toBe(group);
});

test("a row says when a note was edited", () => {
    const shown = (edited: string) => showEdited({...NOTE, edited}, TODAY);

    expect(shown("2027-01-01")).toBe("08:00");
    expect(shown("2026-12-31")).toBe("Yesterday");
    expect(shown("2026-12-30")).toBe("Wednesday");
    expect(shown("2026-12-12")).toBe("12 Dec");
    expect(shown("2026-10-14")).toBe("14 Oct 2026");
});

test("pinned notes come first in every order", () => {
    const pinned = {...NOTE, edited: "2020-01-02", id: "b", isPinned: true, title: "Z"};

    for (const order of ["Date Edited", "Date Created", "Title"] as const)
        expect(sortNotes([NOTE, pinned], order)[0]?.id).toBe("b");
    const names = (isByDate: boolean, order: "Date Edited" | "Title") =>
        groupNotes([NOTE, pinned], {isByDate, order, today: TODAY}).map(({name}) => name);

    expect(names(true, "Date Edited")).toEqual(["Pinned", "Previous 30 Days"]);
    expect(names(true, "Title")).toEqual(["Pinned", "Notes"]);
    expect(groupNotes([NOTE], {isByDate: false, order: "Title", today: TODAY})).toEqual([
        {notes: [NOTE]},
    ]);
});

test("all and any combine rules", () => {
    const today = "2026-12-26";
    const rules: Rule[] = [
        {kind: "Tag", value: "work"},
        {kind: "Date edited", value: "Last 7 days"},
    ];
    const old = {...NOTE, edited: "2026-12-19"};

    expect(fitsRules(rules, "all", NOTE, today)).toBe(true);
    expect(fitsRules(rules, "all", old, today)).toBe(false);
    expect(fitsRules(rules, "any", old, today)).toBe(true);
    expect(fitsRules([], "all", NOTE, today)).toBe(false);
    expect(daysOf("Last 3 months", "2026-05-31")).toEqual(["2026-02-28", "2026-05-31"]);
});

test("a tag goes from picked to left out to not picked", () => {
    let filter = clickTag(clickTag(NO_TAGS, "a"), "b");

    expect(fitsTags(filter, ["a", "b"])).toBe(true);
    expect(fitsTags(filter, ["a"])).toBe(false);
    filter = {...filter, matching: "any"};
    expect(fitsTags(filter, ["a"])).toBe(true);
    filter = clickTag(filter, "b");
    expect(fitsTags(filter, ["a", "b"])).toBe(false);
    filter = clickTag(clickTag(clickTag(filter, "b"), "a"), "a");
    expect(filter).toEqual({...NO_TAGS, matching: "any"});
    // With nothing picked, every tagged note is shown.
    expect(fitsTags(filter, ["x"])).toBe(true);
    expect(fitsTags(filter, [])).toBe(false);
});

test("the notes of the examples only name what is there", () => {
    const ids = NOTES.map(({id}) => id);
    const folders = FOLDERS.map(({id}) => id);

    expect(new Set(ids).size).toBe(ids.length);
    for (const {created, edited, folder, links} of NOTES) {
        expect(ids).toEqual(expect.arrayContaining([...links]));
        if (folder !== undefined) expect(folders).toContain(folder);
        expect(created <= edited && edited <= TODAY).toBe(true);
    }
    expect(isInside(FOLDERS, "travel", "personal")).toBe(true);
    expect(isInside(FOLDERS, "personal", "travel")).toBe(false);
});
