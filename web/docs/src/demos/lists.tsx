import {makeBlocks} from "@/editor/blocks";

import {Paper} from "./paper";

const TO_DOS = makeBlocks(
    {checked: true, kind: "todo", text: "Book the train"},
    {kind: "todo", text: "Pack"},
    {depth: 1, kind: "todo", text: "Passport"},
    {depth: 1, kind: "todo", text: "Charger"},
    {kind: "todo", text: "Water the plants"},
    {},
);

const ERRANDS = makeBlocks(
    {kind: "todo", text: "Bread"},
    {kind: "todo", text: "Coffee"},
    {kind: "todo", text: "Tomatoes"},
);

const MIXED = makeBlocks(
    {kind: "h2", text: "Saturday"},
    {text: "Water the plants"},
    {text: "Buy bread"},
    {text: "Call Ana"},
    {kind: "quote", text: "Nothing else today"},
);

export function WorkingWithBlocksDemo() {
    return <Paper blocks={MIXED} label="Example of a note with a few blocks" />;
}

export function ToDoDemo() {
    return <Paper blocks={TO_DOS} label="Example of a to-do list" placeholder="Type [] here" />;
}

export function SortedToDoDemo() {
    return <Paper sort blocks={ERRANDS} label="Example of a list that sorts ticked to-dos" />;
}

const BULLETS = makeBlocks(
    {kind: "bullet", text: "Things to see"},
    {depth: 1, kind: "bullet", text: "The old market"},
    {depth: 2, kind: "bullet", text: "Closed on Sundays"},
    {depth: 1, kind: "bullet", text: "The lighthouse"},
    {kind: "bullet", text: "Things to eat"},
    {},
);

const NUMBERS = makeBlocks(
    {kind: "number", text: "Boil the water"},
    {kind: "number", text: "Add the tea"},
    {depth: 1, kind: "number", text: "Two spoons for a pot"},
    {depth: 1, kind: "number", text: "One for a cup"},
    {kind: "number", text: "Wait four minutes"},
    {},
);

const TOGGLES = makeBlocks(
    {kind: "toggle", text: "What do I need for the boat?"},
    {depth: 1, kind: "bullet", text: "A warm jacket"},
    {depth: 1, kind: "bullet", text: "The tickets, on paper"},
    {kind: "toggle", open: false, text: "When does it leave?"},
    {depth: 1, text: "At 9:15 from the south pier."},
);

export function BulletsDemo() {
    return (
        <Paper
            blocks={BULLETS}
            label="Example of a bulleted list"
            placeholder="Type - and a space"
        />
    );
}

export function NumbersDemo() {
    return (
        <Paper
            blocks={NUMBERS}
            label="Example of a numbered list"
            placeholder="Type 1. and a space"
        />
    );
}

export function TogglesDemo() {
    return <Paper blocks={TOGGLES} label="Example of toggles" />;
}
