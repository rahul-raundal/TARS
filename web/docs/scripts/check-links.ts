/** Checks that every link in the built site goes to a page and heading that exist. */

import {Glob} from "bun";

const OUT = `${import.meta.dir}/../out`;

const pages = new Map<string, {ids: Set<string>; links: string[]}>();

for await (const file of new Glob("**/*.html").scan(OUT)) {
    const ids = new Set<string>();
    const links: string[] = [];

    await new HTMLRewriter()
        .on("[id]", {element: (element) => void ids.add(element.getAttribute("id") ?? "")})
        .on("a[href]", {element: (element) => void links.push(element.getAttribute("href") ?? "")})
        .transform(new Response(Bun.file(`${OUT}/${file}`)))
        .text();

    const path = `/${file.replaceAll("\\", "/")}`.replace(/(\/index)?\.html$/, "") || "/";

    pages.set(path, {ids, links});
}

const broken = [...pages].flatMap(([from, {links}]) =>
    links
        .filter((link) => {
            const {hash, origin, pathname} = new URL(link, `http://site${from}`);

            if (origin !== "http://site") return false;
            const page = pages.get(pathname.replace(/(.)\/$/, "$1"));

            return !page || (hash !== "" && !page.ids.has(decodeURIComponent(hash.slice(1))));
        })
        .map((link) => `${from} → ${link}`),
);

if (pages.size < 2) broken.push("There are no pages in out/. Run `bun run build` first.");
for (const line of broken) console.error(line);
console.log(`${pages.size} pages, ${broken.length} broken links`);
process.exitCode = broken.length > 0 ? 1 : 0;
