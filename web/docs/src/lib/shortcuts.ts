interface Shortcut {
    /** More than one if they do the same, or go with the parts of the label. */
    readonly keys: readonly string[];
    readonly label: string;
}

interface ShortcutGroup {
    readonly shortcuts: readonly Shortcut[];
    readonly title: string;
}

/**
 * The shortcuts that can be changed, in the order of the settings. A test compares them
 * with the code of the app.
 */
export const CHANGEABLE: readonly ShortcutGroup[] = [
    {
        shortcuts: [
            {keys: ["Ctrl+N"], label: "New note"},
            {keys: ["Ctrl+P", "Ctrl+K"], label: "Search all notes"},
            {keys: ["Ctrl+F"], label: "Find in this note"},
            {keys: ["Ctrl+T"], label: "New tab"},
            {keys: ["Ctrl+W"], label: "Close the tab"},
            {keys: ["Ctrl+Shift+T"], label: "Reopen a closed tab"},
            {keys: ["Ctrl+Tab"], label: "Next tab"},
            {keys: ["Ctrl+Shift+Tab"], label: "Previous tab"},
            {keys: ["Ctrl+Shift+N"], label: "New window"},
            {keys: ["Ctrl+["], label: "Back"},
            {keys: ["Ctrl+]"], label: "Forward"},
            {keys: ["Ctrl+Shift+U"], label: "Go to the page around this one"},
            {keys: ["Ctrl+L"], label: "Copy the link to this note"},
            {keys: ["Ctrl+Shift+O"], label: "Page options"},
            {keys: ["F6"], label: "Go to the sidebar, the list or the note"},
            {keys: ["Shift+F6"], label: "Go the other way round"},
        ],
        title: "Notes and windows",
    },
    {
        shortcuts: [
            {keys: ["Ctrl+\\"], label: "Sidebar"},
            {keys: ["Ctrl+G"], label: "Graph"},
            {keys: ["Ctrl+Shift+G"], label: "Graph around this note"},
            {keys: ["Ctrl+Shift+A"], label: "Attachments"},
            {keys: ["Ctrl+Shift+C"], label: "Calendar"},
            {keys: ["Ctrl+Shift+L"], label: "Light or dark"},
            {keys: ["Ctrl+="], label: "Larger"},
            {keys: ["Ctrl+-"], label: "Smaller"},
            {keys: ["Ctrl+0"], label: "Normal size"},
            {keys: ["Ctrl+,"], label: "Settings"},
        ],
        title: "What is shown",
    },
    {
        shortcuts: [
            {keys: ["Ctrl+B"], label: "Bold"},
            {keys: ["Ctrl+I"], label: "Italic"},
            {keys: ["Ctrl+U"], label: "Underline"},
            {keys: ["Ctrl+Shift+S"], label: "Strikethrough"},
            {keys: ["Ctrl+E"], label: "Code"},
            {keys: ["Ctrl+K"], label: "Link"},
            {keys: ["Ctrl+Shift+E"], label: "Equation"},
            {keys: ["Ctrl+Shift+M"], label: "Comment"},
            {keys: ["Ctrl+Shift+H"], label: "Last used colour"},
            {keys: ["Ctrl+Shift+V"], label: "Paste without formatting"},
        ],
        title: "Text",
    },
    {
        shortcuts: [
            {keys: ["Ctrl+/"], label: "Menu of the block"},
            {keys: ["Ctrl+D"], label: "Duplicate"},
            {keys: ["Ctrl+Shift+Up"], label: "Move up"},
            {keys: ["Ctrl+Shift+Down"], label: "Move down"},
            {keys: ["Ctrl+Alt+T"], label: "Open or close all toggles"},
            {keys: ["Ctrl+Shift+0"], label: "Turn into text"},
            {keys: ["Ctrl+Shift+1"], label: "Turn into heading 1"},
            {keys: ["Ctrl+Shift+2"], label: "Turn into heading 2"},
            {keys: ["Ctrl+Shift+3"], label: "Turn into heading 3"},
            {keys: ["Ctrl+Shift+4"], label: "Turn into a to-do"},
            {keys: ["Ctrl+Shift+5"], label: "Turn into a bulleted list"},
            {keys: ["Ctrl+Shift+6"], label: "Turn into a numbered list"},
            {keys: ["Ctrl+Shift+7"], label: "Turn into a toggle"},
            {keys: ["Ctrl+Shift+9"], label: "Turn into a page"},
        ],
        title: "Blocks",
    },
];

/** The shortcuts that stay as they are. */
const FIXED: readonly ShortcutGroup[] = [
    {
        shortcuts: [
            {keys: ["/"], label: "Open the menu with all blocks"},
            {keys: ["Tab"], label: "Put a block inside the one above"},
            {keys: ["Shift+Tab"], label: "Take it out again"},
            {keys: ["Shift+Enter"], label: "New line in the same block"},
            {keys: ["Ctrl+Enter"], label: "Tick a to-do, or open a toggle or page"},
            {keys: ["Ctrl+Z"], label: "Undo"},
            {keys: ["Ctrl+Y", "Ctrl+Shift+Z"], label: "Redo"},
            {keys: ["Ctrl+X", "Ctrl+C", "Ctrl+V"], label: "Cut, copy and paste"},
            {keys: ["Ctrl+A"], label: "Select everything"},
        ],
        title: "While you write",
    },
    {
        shortcuts: [
            {keys: ["Up", "Down"], label: "Go through the folders"},
            {keys: ["Right", "Left"], label: "Open or close a folder"},
            {keys: ["F2"], label: "Rename the folder"},
            {keys: ["Delete"], label: "Delete the folder"},
        ],
        title: "Sidebar",
    },
    {
        shortcuts: [
            {keys: ["Up", "Down"], label: "Go through the notes"},
            {keys: ["Enter"], label: "Open the note"},
            {keys: ["Delete"], label: "Delete the note"},
        ],
        title: "List of notes",
    },
    {
        shortcuts: [
            {keys: ["Left", "Right"], label: "Dates before or after"},
            {keys: ["T"], label: "Today"},
            {keys: ["M"], label: "Month"},
            {keys: ["W"], label: "Week"},
        ],
        title: "Calendar",
    },
    {
        shortcuts: [
            {keys: ["Tab", "Shift+Tab"], label: "Next cell, or the one before"},
            {keys: ["Enter"], label: "Change the cell"},
            {keys: ["Delete"], label: "Clear the cell"},
            {keys: ["Shift+Up", "Shift+Down"], label: "Select more cells"},
            {keys: ["Ctrl+D"], label: "Fill down"},
            {keys: ["Ctrl+R"], label: "Fill to the right"},
            {keys: ["Ctrl+Shift+J"], label: "Next row, while a row is open"},
            {keys: ["Ctrl+Shift+K"], label: "Row before, while a row is open"},
        ],
        title: "Databases",
    },
];

export const SHORTCUTS = [...CHANGEABLE, ...FIXED];
