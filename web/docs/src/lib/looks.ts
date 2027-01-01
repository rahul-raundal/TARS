/** The looks of Tars, which are also those of this site. */
export const LOOKS = [
    {id: "classic", name: "Classic", text: "Plain and quiet, with yellow for what is open."},
    {id: "dots", name: "Dot matrix", text: "Black, white and one red, with titles made of dots."},
    {id: "glass", name: "Glass", text: "Clear panes in front of a picture."},
    {
        id: "blueprint",
        name: "Blueprint",
        text: "Lines on blue or white paper, with handwritten titles.",
    },
] as const;

export type Look = (typeof LOOKS)[number]["id"];

export const LOOK_KEY = "tars-look";

export function isLook(value: unknown): value is Look {
    return LOOKS.some(({id}) => id === value);
}
