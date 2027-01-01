import type {ComponentType} from "react";

import {
    ButtonPicture,
    CodePicture,
    ColoursPicture,
    ColumnsPicture,
    ContentsPicture,
    DrawingPicture,
    EmojiPicture,
    EquationPicture,
    FilePicture,
    ImagePicture,
    MentionPicture,
    MermaidPicture,
    SoundPicture,
    SyncedPicture,
    TablePicture,
    TagsPicture,
    TextStylesPicture,
    WebPicture,
    blocksPicture,
} from "./pictures";

export interface BlockInfo {
    Picture: ComponentType;
    /** The name of its page in `content/docs/blocks`. */
    page: string;
    title: string;
    /** Other words that find it. */
    words: string;
}

interface BlockGroup {
    blocks: readonly BlockInfo[];
    id: string;
    title: string;
}

/** Every block that has a page, in the order of the sidebar. */
export const CATALOG: readonly BlockGroup[] = [
    {
        blocks: [
            {
                Picture: TextStylesPicture,
                page: "text-styles",
                title: "Text styles",
                words: "bold italic underline strikethrough code link",
            },
            {
                Picture: ColoursPicture,
                page: "colours",
                title: "Colours",
                words: "colors background highlight red yellow green blue",
            },
            {
                Picture: blocksPicture(
                    {kind: "h1", text: "Lisbon"},
                    {kind: "h2", text: "Monday"},
                    {kind: "h3", text: "Morning"},
                ),
                page: "headings",
                title: "Headings",
                words: "title h1 h2 h3",
            },
            {
                Picture: blocksPicture({
                    kind: "quote",
                    text: "So calm that we counted the boats twice.",
                }),
                page: "quote",
                title: "Quote",
                words: "citation",
            },
            {
                Picture: blocksPicture({kind: "callout", text: "Closed on Mondays"}),
                page: "callout",
                title: "Callout",
                words: "note box tip info",
            },
            {
                Picture: blocksPicture({text: "This week"}, {kind: "divider"}, {text: "Next week"}),
                page: "divider",
                title: "Divider",
                words: "line rule separator",
            },
        ],
        id: "text",
        title: "Text",
    },
    {
        blocks: [
            {
                Picture: blocksPicture(
                    {kind: "bullet", text: "Things to see"},
                    {depth: 1, kind: "bullet", text: "The market"},
                    {kind: "bullet", text: "Things to eat"},
                ),
                page: "bulleted-list",
                title: "Bulleted list",
                words: "bullet point unordered",
            },
            {
                Picture: blocksPicture(
                    {kind: "number", text: "Boil the water"},
                    {kind: "number", text: "Add the tea"},
                    {kind: "number", text: "Wait"},
                ),
                page: "numbered-list",
                title: "Numbered list",
                words: "ordered steps",
            },
            {
                Picture: blocksPicture(
                    {checked: true, kind: "todo", text: "Book the train"},
                    {kind: "todo", text: "Pack"},
                    {depth: 1, kind: "todo", text: "Passport"},
                ),
                page: "to-do-list",
                title: "To-do list",
                words: "task todo checkbox checklist",
            },
            {
                Picture: blocksPicture(
                    {kind: "toggle", text: "What to bring?"},
                    {depth: 1, text: "A warm jacket"},
                    {kind: "toggle", open: false, text: "When?"},
                ),
                page: "toggle-list",
                title: "Toggle list",
                words: "fold collapse hide",
            },
        ],
        id: "lists",
        title: "Lists",
    },
    {
        blocks: [
            {
                Picture: ColumnsPicture,
                page: "columns",
                title: "Columns",
                words: "side by side layout",
            },
            {Picture: TablePicture, page: "table", title: "Table", words: "grid rows cells"},
            {
                Picture: ContentsPicture,
                page: "table-of-contents",
                title: "Table of contents",
                words: "outline breadcrumb headings",
            },
        ],
        id: "layout",
        title: "Layout",
    },
    {
        blocks: [
            {
                Picture: ImagePicture,
                page: "image",
                title: "Image",
                words: "picture photo crop caption",
            },
            {
                Picture: DrawingPicture,
                page: "drawing",
                title: "Drawing",
                words: "sketch pen whiteboard",
            },
            {
                Picture: SoundPicture,
                page: "video-and-audio",
                title: "Video and audio",
                words: "sound music film player",
            },
            {
                Picture: FilePicture,
                page: "files-and-pdf",
                title: "Files and PDF",
                words: "attachment document",
            },
            {
                Picture: WebPicture,
                page: "web-pages",
                title: "Web pages",
                words: "bookmark embed link mention youtube",
            },
        ],
        id: "media",
        title: "Media",
    },
    {
        blocks: [
            {
                Picture: CodePicture,
                page: "code",
                title: "Code",
                words: "programming language syntax",
            },
            {
                Picture: EquationPicture,
                page: "equation",
                title: "Equation",
                words: "maths latex formula",
            },
            {
                Picture: MermaidPicture,
                page: "mermaid-diagram",
                title: "Mermaid diagram",
                words: "flowchart chart graph",
            },
        ],
        id: "code-and-maths",
        title: "Code and maths",
    },
    {
        blocks: [
            {
                Picture: MentionPicture,
                page: "mentions-and-dates",
                title: "Mentions and dates",
                words: "link page reminder @ [[",
            },
            {Picture: TagsPicture, page: "tags", title: "Tags", words: "label topic hashtag #"},
            {Picture: EmojiPicture, page: "emoji", title: "Emoji", words: "smiley icon :"},
        ],
        id: "inside-a-line",
        title: "Inside a line",
    },
    {
        blocks: [
            {
                Picture: SyncedPicture,
                page: "synced-block",
                title: "Synced block",
                words: "copy reuse same",
            },
            {
                Picture: ButtonPicture,
                page: "button",
                title: "Button",
                words: "template automate steps click",
            },
        ],
        id: "reuse",
        title: "Reuse",
    },
];
