import {Glob} from "bun";
import {expect, test} from "bun:test";

import {CHANGEABLE} from "@/lib/shortcuts";

const CRATES = `${import.meta.dir}/../../../crates`;

/** `ctrl-shift-l` as people write it. */
function written(keys: string): string {
    const parts = keys.endsWith("--") ? [...keys.slice(0, -2).split("-"), "-"] : keys.split("-");

    return parts.map((part) => part.charAt(0).toUpperCase() + part.slice(1)).join("+");
}

/** The keys that the app binds in its windows and the editor, by the name of the action. */
async function boundKeys(): Promise<Map<string, string[]>> {
    const bound = new Map<string, string[]>();

    for await (const file of new Glob("{tars_ui,tars_editor}/src/**/*.rs").scan(CRATES)) {
        const source = await Bun.file(`${CRATES}/${file}`).text();

        for (const [, keys = "", action = ""] of source.matchAll(
            /KeyBinding::new\(\s*"([^"]+)",\s*(\w+),\s*(?:window|editor)\b/g,
        )) {
            bound.set(action, [...(bound.get(action) ?? []), written(keys.replace("\\\\", "\\"))]);
        }
    }

    return bound;
}

test("the page has the shortcuts of the settings, with the keys of the app", async () => {
    const source = await Bun.file(`${CRATES}/tars_ui/src/shortcuts.rs`).text();
    const list = source.slice(source.indexOf("GROUPS"), source.indexOf("const fn command"));
    const bound = await boundKeys();
    const inApp = [...list.matchAll(/command\("\w+::(\w+)", "([^"]+)"\)/g)].map(
        ([, action = "", label = ""]) => ({
            // `Ctrl++` is for keyboards with a plus of its own, and would only confuse.
            keys: (bound.get(action) ?? []).filter((keys) => !keys.endsWith("++")).sort(),
            label,
        }),
    );

    expect(inApp.length).toBeGreaterThan(40);
    expect(
        CHANGEABLE.flatMap(({shortcuts}) =>
            shortcuts.map(({keys, label}) => ({keys: [...keys].sort(), label})),
        ),
    ).toEqual(inApp);
});
