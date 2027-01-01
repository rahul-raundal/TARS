import type {Day} from "@/database/dates";

/** The day on which the examples with notes take place. A Friday. */
export const TODAY: Day = "2027-01-01";

export type FileKind = "Photos & Videos" | "Audio" | "Documents" | "Websites";

export interface NoteFile {
    readonly kind: FileKind;
    readonly name: string;
    /** What can be read in a PDF. */
    readonly text?: string;
}

export interface Note {
    readonly id: string;
    readonly title: string;
    readonly text: string;
    /** `undefined` for notes that are in Notes. */
    readonly folder?: string;
    readonly tags: readonly string[];
    readonly created: Day;
    readonly edited: Day;
    /** When it was edited on that day. */
    readonly time: string;
    readonly isPinned?: boolean;
    /** For notes with to-dos. */
    readonly checklist?: "unticked" | "ticked";
    /** The IDs of the notes that it links to. */
    readonly links: readonly string[];
    readonly files: readonly NoteFile[];
}

export interface Folder {
    readonly id: string;
    readonly name: string;
    readonly parent?: string;
}

export const FOLDERS: readonly Folder[] = [
    {id: "work", name: "Work"},
    {id: "personal", name: "Personal"},
    {id: "travel", name: "Travel", parent: "personal"},
    {id: "recipes", name: "Recipes"},
];

const START = {files: [], links: [], tags: [], time: "12:00"} as const;

/** One set of notes for the examples about folders, lists, search, links and the graph. */
export const NOTES: readonly Note[] = [
    {
        ...START,
        checklist: "unticked",
        created: "2026-12-10",
        edited: "2027-01-01",
        folder: "travel",
        id: "trip-plan",
        isPinned: true,
        links: ["packing", "tickets", "market"],
        tags: ["trip"],
        text: "Four days, one backpack. The train leaves at 7:40.",
        time: "10:42",
        title: "Trip plan",
    },
    {
        ...START,
        created: "2026-12-30",
        edited: "2027-01-01",
        folder: "work",
        id: "meeting",
        links: ["start-page", "announcement"],
        tags: ["work"],
        text: "Ship the new start page on Monday. Keep the old one until Friday.",
        time: "09:15",
        title: "Meeting notes",
    },
    {
        ...START,
        checklist: "unticked",
        created: "2026-12-28",
        edited: "2026-12-31",
        folder: "travel",
        id: "packing",
        links: ["tickets"],
        tags: ["trip"],
        text: "Passport, charger, rain jacket and a book for the train.",
        title: "Packing list",
    },
    {
        ...START,
        created: "2026-12-30",
        edited: "2026-12-30",
        folder: "work",
        id: "announcement",
        links: ["start-page"],
        tags: ["work", "idea"],
        text: "Tell everyone about the new start page in three sentences.",
        title: "Announcement",
    },
    {
        ...START,
        created: "2026-12-29",
        edited: "2026-12-29",
        files: [
            {
                kind: "Documents",
                name: "train-tickets.pdf",
                text: "Reservation 4711. Platform 6. Show this page on the train.",
            },
        ],
        folder: "travel",
        id: "tickets",
        tags: ["trip"],
        text: "Coach 4, two seats by the window.",
        title: "Train tickets",
    },
    {
        ...START,
        created: "2026-12-14",
        edited: "2026-12-27",
        files: [{kind: "Websites", name: "The start page today"}],
        folder: "work",
        id: "start-page",
        tags: ["work"],
        text: "One search box, the last five notes, and nothing else.",
        title: "New start page",
    },
    {
        ...START,
        created: "2026-12-21",
        edited: "2026-12-22",
        files: [{kind: "Photos & Videos", name: "market-hall.jpg"}],
        folder: "travel",
        id: "market",
        links: ["soup"],
        tags: ["trip", "food"],
        text: "The stall at the back has the best soup.",
        title: "Lunch at the market",
    },
    {
        ...START,
        created: "2026-11-02",
        edited: "2026-12-20",
        folder: "recipes",
        id: "soup",
        links: ["bread"],
        tags: ["food"],
        text: "Roast the tomatoes first. Serve it with bread.",
        title: "Tomato soup",
    },
    {
        ...START,
        checklist: "ticked",
        created: "2026-12-01",
        edited: "2026-12-15",
        folder: "personal",
        id: "gifts",
        tags: ["idea"],
        text: "A teapot for Ana, and a book for Tom.",
        title: "Gift ideas",
    },
    {
        ...START,
        checklist: "unticked",
        created: "2026-09-18",
        edited: "2026-12-12",
        folder: "personal",
        id: "books",
        text: "Books that other people would not stop talking about.",
        title: "Reading list",
    },
    {
        ...START,
        created: "2026-10-04",
        edited: "2026-11-30",
        files: [
            {kind: "Photos & Videos", name: "first-loaf.jpg"},
            {kind: "Audio", name: "crust.mp3"},
        ],
        folder: "recipes",
        id: "bread",
        tags: ["food"],
        text: "Flour, water, salt and a night of waiting.",
        title: "Bread",
    },
    {
        ...START,
        created: "2026-10-14",
        edited: "2026-10-14",
        id: "bike",
        text: "The back wheel needs a new tyre, 28 inches.",
        title: "Bike repair",
    },
    {
        ...START,
        created: "2026-04-06",
        edited: "2026-09-02",
        id: "garden",
        tags: ["idea"],
        text: "Beans along the fence, herbs beside the door.",
        title: "Garden",
    },
];
