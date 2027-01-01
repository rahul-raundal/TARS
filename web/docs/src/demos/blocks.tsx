import {makeBlocks} from "@/editor/blocks";

import {Paper} from "./paper";

const START = makeBlocks(
    {kind: "h2", text: "Packing list"},
    {text: "Every line is a block. Type / in the empty line below."},
    {},
);
const HEADINGS = makeBlocks(
    {kind: "h1", text: "A week in Lisbon"},
    {kind: "h2", text: "Monday"},
    {kind: "h3", text: "Morning"},
    {text: "Coffee, then the tram up the hill."},
);
const QUOTE = makeBlocks(
    {text: "From the letter:"},
    {kind: "quote", text: "The sea was so calm that we counted the boats twice."},
    {},
);
const CALLOUT = makeBlocks(
    {kind: "callout", text: "The museum is closed on Mondays."},
    {text: "Click at the end of the callout and press Enter to write more inside it."},
);
const DIVIDER = makeBlocks({text: "Done this week"}, {kind: "divider"}, {text: "Next week"}, {});

export function BlocksDemo() {
    return <Paper blocks={START} label="Example with three blocks" placeholder="Type / here" />;
}

export function HeadingsDemo() {
    return <Paper blocks={HEADINGS} label="Example with headings" />;
}

export function QuoteDemo() {
    return (
        <Paper
            blocks={QUOTE}
            label="Example with a quote"
            placeholder="Type a quote mark and a space"
        />
    );
}

export function CalloutDemo() {
    return <Paper blocks={CALLOUT} label="Example with a callout" />;
}

export function DividerDemo() {
    return <Paper blocks={DIVIDER} label="Example with a divider" placeholder="Type --- here" />;
}
