import type {DemoInfo, DemoKey} from "./types";

import {ButtonDemo, DatesDemo, EmojiDemo, SyncedDemo, TagsDemo} from "./advanced";
import {BlocksDemo, CalloutDemo, DividerDemo, HeadingsDemo, QuoteDemo} from "./blocks";
import {AutomationDemo, FormDemo, RowButtonDemo, TemplatesDemo} from "./databases/automate";
import {DependenciesDemo, FormulasDemo, RelationsDemo, SubItemsDemo} from "./databases/connect";
import {FilterDemo, PropertiesDemo, SortDemo, TotalsDemo} from "./databases/rows";
import {TableViewDemo} from "./databases/table";
import {
    BoardDemo,
    CalendarDemo,
    ChartDemo,
    DatabaseDemo,
    GalleryDemo,
    ListDemo,
    TimelineDemo,
} from "./databases/views";
import {BreadcrumbDemo, ColumnsDemo, ContentsDemo, TableDemo} from "./layout";
import {
    BulletsDemo,
    NumbersDemo,
    SortedToDoDemo,
    ToDoDemo,
    TogglesDemo,
    WorkingWithBlocksDemo,
} from "./lists";
import {DrawingDemo, FileDemo, ImageDemo, SoundDemo, WebDemo} from "./media";
import {AttachmentsDemo} from "./notes/attachments";
import {SmartFolderDemo, TagFilterDemo} from "./notes/filters";
import {FoldersDemo} from "./notes/folders";
import {GraphDemo, LocalGraphDemo} from "./notes/graph";
import {LinksDemo} from "./notes/links";
import {DeletedDemo, NotesListDemo} from "./notes/lists";
import {IconAndCoverDemo, NoteTemplatesDemo, PageOptionsDemo} from "./notes/pages";
import {FindDemo, SearchDemo} from "./notes/search";
import {TabsDemo} from "./notes/tabs";
import {CalendarsDemo} from "./plan/calendars";
import {CommentsDemo} from "./plan/comments";
import {QuickNotesDemo} from "./plan/quick-notes";
import {RemindersDemo} from "./plan/reminders";
import {SettingsDemo} from "./settings/settings";
import {VersionsDemo} from "./settings/versions";
import {CodeDemo, EquationDemo, MermaidDemo} from "./technical";
import {ColoursDemo, TextStylesDemo} from "./text";
import {WindowDemo} from "./window";

const NEST: DemoKey[] = [
    {does: "Puts the line inside the one above", press: "Tab"},
    {does: "Takes it out again", press: "Shift+Tab"},
];
const MOVE: DemoKey[] = [
    {does: "Moves it up, with everything inside", press: "Ctrl+Shift+Up"},
    {does: "Moves it down, with everything inside", press: "Ctrl+Shift+Down"},
];

/** Every example, by the name that pages use: `<Demo name="to-do-list" />`. */
export const DEMOS = {
    automation: {
        Component: AutomationDemo,
        keys: [
            {click: "A status", does: "Pick Done, and Paid is ticked too"},
            {click: "The first box", does: "Turns the automation off"},
        ],
        wide: true,
    },
    blocks: {
        Component: BlocksDemo,
        keys: [
            {does: "Opens the menu with all blocks", type: "/"},
            {does: "Goes through the menu", press: "Down"},
            {does: "Adds the block", press: "Enter"},
            {does: "Undoes the last change", press: "Ctrl+Z"},
        ],
    },
    "board-view": {
        Component: BoardDemo,
        keys: [
            {
                click: "A card",
                does: "Opens its page. Drag it to another column to change its status",
            },
            {click: "New", does: "Adds a card with the status of that column"},
            {does: "Undoes the last change", press: "Ctrl+Z"},
        ],
        wide: true,
    },
    breadcrumb: {
        Component: BreadcrumbDemo,
        keys: [{click: "A name", does: "Opens that page"}],
    },
    "bulleted-list": {
        Component: BulletsDemo,
        keys: [
            {does: "Makes a bullet, at the start of a line", type: "- "},
            {does: "Adds another one. In an empty bullet, ends the list", press: "Enter"},
            ...NEST,
            ...MOVE,
        ],
    },
    button: {
        Component: ButtonDemo,
        keys: [{click: "New morning", does: "Adds the blocks below the button"}],
    },
    "calendar-view": {
        Component: CalendarDemo,
        keys: [
            {click: "An entry", does: "Opens its page. Drag it to change the date"},
            {click: "The plus on a day", does: "Adds a page with that date"},
        ],
        wide: true,
    },
    callout: {
        Component: CalloutDemo,
        keys: [
            {does: "Adds a line inside the callout", press: "Enter"},
            {does: "Undoes the last change", press: "Ctrl+Z"},
        ],
    },
    "chart-view": {
        Component: ChartDemo,
        keys: [{click: "A part", does: "Shows the rows it was made from"}],
        wide: true,
    },
    code: {
        Component: CodeDemo,
        keys: [
            {click: "Wrap", does: "Breaks long lines instead of scrolling"},
            {click: "The two sheets", does: "Copies the code"},
        ],
    },
    colours: {
        Component: ColoursDemo,
        keys: [
            {click: "The first row", does: "Colours the text"},
            {click: "The second row", does: "Colours what is behind it"},
        ],
    },
    columns: {
        Component: ColumnsDemo,
        keys: [{click: "The line between", does: "Drag it to make a column wider"}],
        wide: true,
    },
    contents: {
        Component: ContentsDemo,
        keys: [{click: "A heading", does: "Scrolls to it"}],
        wide: true,
    },
    database: {
        Component: DatabaseDemo,
        keys: [
            {click: "A view", does: "Shows the same rows in another way"},
            {click: "A cell", does: "Changes it, in every view"},
            {click: "A card", does: "Opens its page"},
        ],
        wide: true,
    },
    dates: {
        Component: DatesDemo,
        keys: [
            {does: "Also works with a few letters, such as fri", type: "friday"},
            {does: "Counts from today", type: "in 2 weeks"},
        ],
    },
    dependencies: {
        Component: DependenciesDemo,
        keys: [
            {click: "A bar", does: "Drag it later, and what waits for it moves too"},
            {click: "The dot after a bar", does: "Drag it to another bar to make that one wait"},
        ],
        wide: true,
    },
    divider: {
        Component: DividerDemo,
        keys: [
            {does: "Draws a line, in an empty line of text", type: "---"},
            {does: "Removes it, at the start of the line below", press: "Backspace"},
        ],
    },
    drawing: {
        Component: DrawingDemo,
        keys: [{click: "The sheet", does: "Hold and move to draw"}],
    },
    emoji: {
        Component: EmojiDemo,
        keys: [{click: "An emoji", does: "Puts it in the text"}],
    },
    equation: {
        Component: EquationDemo,
        keys: [{click: "A name", does: "Shows the formula and what was written for it"}],
    },
    file: {Component: FileDemo, keys: []},
    filters: {
        Component: FilterDemo,
        keys: [
            {click: "Add filter", does: "Adds a rule. Nothing happens until it has a value"},
            {click: "New", does: "Adds a row that fits the filters"},
        ],
        wide: true,
    },
    "form-view": {
        Component: FormDemo,
        keys: [
            {click: "Submit", does: "Adds your answers to the table below"},
            {click: "Edit form", does: "Changes the questions"},
        ],
        wide: true,
    },
    formulas: {
        Component: FormulasDemo,
        keys: [
            {click: "A name", does: "Shows another formula"},
            {click: "A date, price or box", does: "Change it, and the formula follows"},
        ],
        wide: true,
    },
    "gallery-view": {
        Component: GalleryDemo,
        keys: [{click: "A card", does: "Opens its page over the cards"}],
        wide: true,
    },
    headings: {
        Component: HeadingsDemo,
        keys: [
            {does: "Makes a large heading, at the start of a line", type: "# "},
            {does: "Makes a medium one", type: "## "},
            {does: "Makes a small one", type: "### "},
            {does: "Turns the line into a large heading", press: "Ctrl+Shift+1"},
            {does: "Turns it back into text", press: "Ctrl+Shift+0"},
        ],
    },
    image: {Component: ImageDemo, keys: []},
    "list-view": {
        Component: ListDemo,
        keys: [{click: "A row", does: "Opens its page beside the list"}],
        wide: true,
    },
    mermaid: {
        Component: MermaidDemo,
        keys: [{click: "The source", does: "Change a word in brackets to change its box"}],
    },
    "numbered-list": {
        Component: NumbersDemo,
        keys: [
            {does: "Makes a number, at the start of a line", type: "1. "},
            {does: "Adds the next one. In an empty item, ends the list", press: "Enter"},
            ...NEST,
            ...MOVE,
        ],
    },
    properties: {
        Component: PropertiesDemo,
        keys: [{click: "A value", does: "Changes it"}],
        wide: true,
    },
    quote: {
        Component: QuoteDemo,
        keys: [
            {does: "Makes a quote, at the start of a line", type: '" '},
            {does: "Starts a new line inside the quote", press: "Shift+Enter"},
        ],
    },
    relations: {
        Component: RelationsDemo,
        keys: [
            {click: "Bookings or Trip", does: "Links pages. The other side changes too"},
            {click: "A price", does: "Changes the sum beside the trip"},
        ],
        wide: true,
    },
    "row-button": {
        Component: RowButtonDemo,
        keys: [
            {click: "Paid", does: "Ticks the box and sets the status"},
            {click: "Add a booking", does: "Adds a page to the database"},
        ],
        wide: true,
    },
    "sort-and-group": {
        Component: SortDemo,
        keys: [
            {click: "The two lists", does: "Pick what to sort and group by"},
            {click: "The dots beside a row", does: "Drag them to move it, if nothing is sorted"},
        ],
        wide: true,
    },
    sound: {Component: SoundDemo, keys: []},
    "sub-items": {
        Component: SubItemsDemo,
        keys: [
            {click: "The arrow", does: "Opens or closes what is under a row"},
            {click: "The dots beside a row", does: "Adds a sub-item"},
        ],
        wide: true,
    },
    synced: {
        Component: SyncedDemo,
        keys: [{click: "Either text", does: "Change it, and the other one changes too"}],
        wide: true,
    },
    table: {
        Component: TableDemo,
        keys: [
            {does: "Goes to the next cell", press: "Tab"},
            {does: "Goes to the cell below", press: "Enter"},
        ],
    },
    "table-view": {
        Component: TableViewDemo,
        keys: [
            {click: "A cell", does: "Changes it. A box is ticked at once"},
            {does: "Goes to the next cell", press: "Tab"},
            {does: "Changes the cell", press: "Enter"},
            {does: "Clears the cell", press: "Delete"},
            {does: "Selects more cells", press: "Shift+Down"},
            {does: "Fills the cells with the first one", press: "Ctrl+D"},
            {does: "Undoes the last change", press: "Ctrl+Z"},
        ],
        wide: true,
    },
    tags: {
        Component: TagsDemo,
        keys: [{does: "Makes a tag, wherever a word can start", type: "#word"}],
    },
    templates: {
        Component: TemplatesDemo,
        keys: [{click: "The arrow beside New", does: "Starts a page from a template"}],
        wide: true,
    },
    "text-styles": {
        Component: TextStylesDemo,
        keys: [
            {does: "Bold", press: "Ctrl+B"},
            {does: "Italic", press: "Ctrl+I"},
            {does: "Underline", press: "Ctrl+U"},
            {does: "Strikethrough", press: "Ctrl+Shift+S"},
            {does: "Code", press: "Ctrl+E"},
        ],
    },
    "timeline-view": {
        Component: TimelineDemo,
        keys: [{click: "A bar", does: "Drag it to move it, or one of its edges to make it longer"}],
        wide: true,
    },
    "to-do-list": {
        Component: ToDoDemo,
        keys: [
            {does: "Makes a to-do, at the start of a line", type: "[]"},
            {does: "Adds another one. In an empty to-do, ends the list", press: "Enter"},
            {does: "Ticks or unticks it", press: "Ctrl+Enter"},
            ...NEST,
            ...MOVE,
        ],
    },
    "to-do-list-sorted": {
        Component: SortedToDoDemo,
        keys: [{click: "A box", does: "Ticks the to-do and moves it below the open ones"}],
    },
    "toggle-list": {
        Component: TogglesDemo,
        keys: [
            {does: "Makes a toggle, at the start of a line", type: "> "},
            {does: "Opens or closes it", press: "Ctrl+Enter"},
            {does: "Writes inside it while it is open", press: "Enter"},
            ...NEST,
        ],
    },
    totals: {
        Component: TotalsDemo,
        keys: [
            {click: "The line below a column", does: "Picks what to work out"},
            {click: "A price", does: "Changes the total"},
        ],
        wide: true,
    },
    web: {
        Component: WebDemo,
        keys: [{click: "A name", does: "Shows the same address in that form"}],
    },
    window: {Component: WindowDemo, keys: [], wide: true},
    // What happens on a day, or beside a note.
    calendars: {
        Component: CalendarsDemo,
        keys: [
            {click: "An event", does: "Shows its details"},
            {does: "Shows a week, after a click in the example", press: "W"},
            {does: "Shows a month", press: "M"},
            {does: "Goes to the next month or week", press: "Right"},
            {does: "Goes back to today", press: "T"},
        ],
        wide: true,
    },
    comments: {
        Component: CommentsDemo,
        keys: [
            {click: "Resolve", does: "Puts the comments away, without deleting them"},
            {click: "Reply…", does: "Answers a comment"},
        ],
        wide: true,
    },
    "quick-notes": {
        Component: QuickNotesDemo,
        keys: [{click: "The icon of Tars", does: "Opens its menu"}],
    },
    reminders: {
        Component: RemindersDemo,
        keys: [
            {click: "The date", does: "Opens and closes the box"},
            {click: "Remind", does: "Changes how long before you are told"},
        ],
    },

    settings: {
        Component: SettingsDemo,
        keys: [
            {click: "A setting", does: "Changes the small window"},
            {click: "Toolbar", does: "Shows the buttons that you can have"},
        ],
        wide: true,
    },
    versions: {
        Component: VersionsDemo,
        keys: [
            {click: "A time", does: "Shows the note as it was"},
            {click: "Restore This Version", does: "Brings it back"},
        ],
        wide: true,
    },

    // Notes, rather than the blocks in them.
    attachments: {
        Component: AttachmentsDemo,
        keys: [
            {click: "A kind", does: "Shows only those files"},
            {click: "A file", does: "Goes to its note"},
        ],
    },
    "deleted-notes": {
        Component: DeletedDemo,
        keys: [
            {click: "The dots, or right-click", does: "Restores a note, or deletes it for good"},
        ],
    },
    folders: {
        Component: FoldersDemo,
        keys: [
            {click: "A note", does: "Drag it to a folder. Folders can be dragged too"},
            {click: "The dots, or right-click", does: "Opens the menu of a folder"},
            {does: "Goes to the next folder", press: "Down"},
            {does: "Opens a folder that has others inside", press: "Right"},
            {does: "Renames the folder", press: "F2"},
            {does: "Deletes the folder", press: "Delete"},
        ],
        wide: true,
    },
    "find-in-note": {
        Component: FindDemo,
        keys: [
            {does: "Goes to the next place", press: "Enter"},
            {does: "Goes to the one before", press: "Shift+Enter"},
        ],
    },
    graph: {
        Component: GraphDemo,
        keys: [
            {click: "A dot", does: "Opens the note. Drag it to move it"},
            {click: "The empty space", does: "Drag it to look around"},
            {does: "Zooms in, after a click on the graph. The wheel does too", press: "+"},
            {does: "Zooms out", press: "-"},
        ],
        wide: true,
    },
    "graph-around": {
        Component: LocalGraphDemo,
        keys: [{click: "A dot", does: "Goes to that note, and puts it in the middle"}],
        wide: true,
    },
    "icon-and-cover": {
        Component: IconAndCoverDemo,
        keys: [{click: "Change icon or Change cover", does: "Picks another one, or removes it"}],
    },
    links: {
        Component: LinksDemo,
        keys: [
            {does: "Finds a note to link to. Its name goes behind it", type: "[["},
            {click: "A link", does: "Opens the note"},
            {click: "1 backlink", does: "Shows the notes that link here"},
        ],
    },
    "note-templates": {
        Component: NoteTemplatesDemo,
        keys: [{click: "The arrow beside the plus", does: "Makes a note from a template"}],
    },
    "notes-list": {
        Component: NotesListDemo,
        keys: [
            {click: "Sort", does: "Changes the order, or takes away the groups"},
            {click: "The dots, or right-click", does: "Pins, duplicates or deletes a note"},
            {does: "Goes to the next note", press: "Down"},
            {does: "Deletes the note", press: "Delete"},
        ],
    },
    "page-options": {
        Component: PageOptionsDemo,
        keys: [{click: "An option", does: "Changes only this page"}],
        wide: true,
    },
    search: {
        Component: SearchDemo,
        keys: [
            {does: "Finds words in any order, from their first letters", type: "best soup"},
            {does: "Finds these words together", type: '"start page"'},
            {does: "Finds notes by their date", type: "notes created last week"},
            {does: "Goes to the next result", press: "Down"},
            {does: "Opens the note", press: "Enter"},
        ],
    },
    "smart-folder": {
        Component: SmartFolderDemo,
        keys: [{click: "A rule", does: "Changes what the folder shows"}],
    },
    tabs: {
        Component: TabsDemo,
        keys: [
            {click: "A link", does: "Opens the note. Hold Ctrl to open it in a new tab"},
            {click: "A tab with the wheel", does: "Closes it, like its cross"},
        ],
    },
    "tag-filter": {
        Component: TagFilterDemo,
        keys: [{click: "A tag", does: "Picks it. Again leaves it out, and once more ends that"}],
    },
    "working-with-blocks": {
        Component: WorkingWithBlocksDemo,
        keys: [
            {does: "Moves the block up", press: "Ctrl+Shift+Up"},
            {does: "Moves it down", press: "Ctrl+Shift+Down"},
            {does: "Puts a copy below", press: "Ctrl+D"},
            {does: "Makes it a to-do", press: "Ctrl+Shift+4"},
            {does: "Makes it text again", press: "Ctrl+Shift+0"},
            {does: "Undoes the last change", press: "Ctrl+Z"},
        ],
    },
} satisfies Record<string, DemoInfo>;

export type DemoName = keyof typeof DEMOS;
