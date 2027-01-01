/**
 * Writes the tables of the page about formula functions from the list in the app.
 * Run it with `bun scripts/formula-functions.ts` after a function was added or changed.
 */

const SOURCE = `${import.meta.dir}/../../../crates/tars_data/src/formula/functions.rs`;
const PAGE = `${import.meta.dir}/../content/docs/databases/formula-functions.mdx`;
const LITERAL = String.raw`"(?:[^"\\]|\\.)*"`;
const GROUPS = {
    Date: "Dates",
    List: "Lists",
    Logic: "Logic",
    Number: "Numbers",
    Page: "Pages",
    Text: "Text",
};

/** The examples of these in the app have the name of another product in them. */
const OWN: Record<string, {formula: string; result: string}> = {
    contains: {formula: 'contains("harbour", "arb")', result: "true"},
    link: {formula: 'link("Tickets", "https://example.com")', result: '"Tickets"'},
    lower: {formula: 'lower("TARS")', result: '"tars"'},
    match: {formula: String.raw`match("room 12, row 7", "\\d+")`, result: '["12", "7"]'},
    replace: {formula: 'replace("go go", "g", "n")', result: '"no go"'},
    replaceAll: {formula: 'replaceAll("go go", "g", "n")', result: '"no no"'},
    style: {formula: 'style("Tickets", "b", "blue")', result: '"Tickets"'},
    substring: {formula: 'substring("harbour", 0, 3)', result: '"har"'},
    test: {formula: String.raw`test("room 12", "\\d")`, result: "true"},
    trim: {formula: 'trim(" tars ")', result: '"tars"'},
    upper: {formula: 'upper("tars")', result: '"TARS"'},
};

interface FormulaFunction {
    readonly about: string;
    readonly examples: readonly {formula: string; result: string}[];
    readonly group: string;
    readonly name: string;
    readonly signature: string;
}

// The strings in the list only use escapes that JSON has too.
const decoded = (literal = '""') => String(JSON.parse(literal));

export async function readFunctions(): Promise<FormulaFunction[]> {
    const source = await Bun.file(SOURCE).text();
    const list = source.slice(
        source.indexOf("\nfunctions! {"),
        source.indexOf("\nimpl Function {"),
    );
    const entry = new RegExp(
        String.raw`^ {4}(\w+) \{$|^ {8}\w+ (${LITERAL}) \[[^\]]*\] \w+ \w+\s+(${LITERAL})\s+(${LITERAL})\s+\{([^}]*(?:${LITERAL}[^}"]*)*)\}`,
        "gm",
    );
    const functions: FormulaFunction[] = [];
    let group = "";

    for (const [, newGroup, name, signature, about, examples = ""] of list.matchAll(entry)) {
        if (newGroup !== undefined) {
            group = GROUPS[newGroup as keyof typeof GROUPS];
            continue;
        }
        const pairs = examples.matchAll(new RegExp(`(${LITERAL}) = (${LITERAL})`, "g"));

        functions.push({
            about: decoded(about),
            examples: [...pairs].map(([, formula, result]) => ({
                formula: decoded(formula),
                result: decoded(result),
            })),
            group,
            name: decoded(name),
            signature: decoded(signature),
        });
    }

    return functions;
}

const escaped = (text: string) => text.replaceAll(/[_|]/g, String.raw`\$&`);
const code = (text: string) => `\`${text.replaceAll("|", "\\|")}\``;

/** A heading with a table for each group, in the order of the app. */
export function functionTables(functions: readonly FormulaFunction[]): string {
    const groups = [...new Set(functions.map(({group}) => group))];

    return groups
        .map((group) => {
            const rows = functions
                .filter((one) => one.group === group)
                .map(({about, examples, name, signature}) => {
                    // One that gives something says more.
                    const example =
                        OWN[name] ?? examples.find(({result}) => result !== "empty") ?? examples[0];
                    const shown = example
                        ? `${code(example.formula)} gives ${example.result === "empty" ? "nothing" : code(example.result)}`
                        : "";

                    return `| ${code(signature)} | ${escaped(about)} | ${shown} |`;
                });

            return [
                `## ${group}`,
                "",
                "| Function | What it gives | Example |",
                "| --- | --- | --- |",
                ...rows,
            ].join("\n");
        })
        .join("\n\n");
}

/** The page up to its first table, which is written by hand. */
export async function readPage(): Promise<{intro: string; tables: string}> {
    const page = await Bun.file(PAGE).text();
    const start = page.indexOf("\n## ") + 1;

    return {intro: page.slice(0, start), tables: page.slice(start)};
}

if (import.meta.main) {
    const {intro} = await readPage();

    await Bun.write(PAGE, `${intro}${functionTables(await readFunctions())}\n`);
    await Bun.$`bunx prettier --write ${PAGE}`;
}
