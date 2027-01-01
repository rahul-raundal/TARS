import type {Blocks} from "@/editor/blocks";

import {makeBlocks} from "@/editor/blocks";

export interface ExampleNote {
    blocks: Blocks;
    date: string;
    folder: "Notes" | "Work" | "Personal";
    group: "Pinned" | "Today" | "Previous 30 Days";
    preview: string;
    title: string;
    when: string;
}

/** The notes in the example window. */
export const NOTES: readonly ExampleNote[] = [
    {
        blocks: makeBlocks(
            {kind: "callout", text: "Four days, one backpack. The train leaves at 7:40."},
            {kind: "h2", text: "Before we go"},
            {checked: true, kind: "todo", text: "Book the train"},
            {kind: "todo", text: "Pack"},
            {depth: 1, kind: "todo", text: "Passport"},
            {depth: 1, kind: "todo", text: "Charger"},
            {kind: "h2", text: "Ideas"},
            {kind: "bullet", text: "Walk along the harbour"},
            {kind: "bullet", text: "Lunch at the market"},
            {},
        ),
        date: "1 January 2027 at 10:42",
        folder: "Personal",
        group: "Pinned",
        preview: "Four days, one backpack. The train…",
        title: "Trip plan",
        when: "10:42",
    },
    {
        blocks: makeBlocks(
            {kind: "h2", text: "Decisions"},
            {kind: "number", text: "Ship the new start page on Monday"},
            {kind: "number", text: "Keep the old one until Friday"},
            {kind: "h2", text: "Open questions"},
            {kind: "toggle", text: "Who writes the announcement?"},
            {depth: 1, text: "Ask on Thursday, after the review."},
            {kind: "quote", text: "If it needs a manual, make it simpler."},
        ),
        date: "1 January 2027 at 09:15",
        folder: "Work",
        group: "Today",
        preview: "Ship the new start page on Monday",
        title: "Meeting notes",
        when: "09:15",
    },
    {
        blocks: makeBlocks(
            {text: "Books that other people would not stop talking about."},
            {checked: true, kind: "todo", text: "A short one for the train"},
            {kind: "todo", text: "The long one from the library"},
            {kind: "divider"},
            {text: "Add one only after finishing one."},
            {},
        ),
        date: "12 December 2026 at 18:20",
        folder: "Notes",
        group: "Previous 30 Days",
        preview: "Books that other people would not…",
        title: "Reading list",
        when: "12 Dec",
    },
];
