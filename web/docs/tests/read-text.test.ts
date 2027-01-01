import {expect, test} from "bun:test";

import {colourCode, findTags, readDate, readSteps} from "@/demos/read-text";

// A Friday.
const TODAY = new Date(2027, 0, 1);

function read(text: string) {
    const date = readDate(text, TODAY);

    return date && `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
}

test("dates are read from words", () => {
    expect(read("Tomorrow")).toBe("2027-1-2");
    expect(read("wed")).toBe("2027-1-6");
    expect(read("friday")).toBe("2027-1-1");
    expect(read("in 3 days")).toBe("2027-1-4");
    expect(read("next month")).toBe("2027-2-1");
    expect(read("last year")).toBe("2026-1-1");
    expect(readDate("in 1 month", new Date(2027, 0, 31))?.getDate()).toBe(28);
    for (const text of ["", "we", "next day", "in some days", "soon"])
        expect(read(text)).toBeNull();
});

test("tags are words with a letter after a #", () => {
    const tags = (text: string) =>
        findTags(text)
            .filter(({isTag}) => isTag)
            .map(({text}) => text);

    expect(tags("#trip with #to_do-2, not a#b or #12")).toEqual(["#trip", "#to_do-2"]);
    expect(
        findTags("a #b c")
            .map(({text}) => text)
            .join(""),
    ).toBe("a #b c");
});

test("a chain of steps is read from a diagram", () => {
    expect(readSteps("graph LR\n  A[Idea] --> B[Draft]\n  B --> C")).toEqual([
        "Idea",
        "Draft",
        "C",
    ]);
    expect(readSteps("flowchart LR\nA --> B --> C")).toEqual(["A", "B", "C"]);
    for (const source of ["", "graph LR", "graph LR\nA[Idea", "graph LR\nA-->B\nA-->C"]) {
        expect(readSteps(source)).toBeNull();
    }
});

test("code keeps all its text when it gets colours", () => {
    const code = 'let a = "b"; // 12\nif a { 1 }';

    expect(
        colourCode(code)
            .map(({text}) => text)
            .join(""),
    ).toBe(code);
    expect(colourCode(code).map(({kind}) => kind)).toContain("keyword");
});
