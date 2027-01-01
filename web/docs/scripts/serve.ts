/** Shows the finished site in `out`, as a web server would. Run `bun run build` first. */
import {existsSync} from "node:fs";
import {join, normalize} from "node:path";

const root = join(import.meta.dir, "..", "out");

if (!existsSync(join(root, "index.html"))) {
    console.error("There is no finished site yet. Run `bun run build` first.");
    process.exit(1);
}

async function find(path: string) {
    for (const name of [path, `${path}.html`, join(path, "index.html")]) {
        const file = Bun.file(join(root, name));

        if (await file.exists()) return file;
    }

    return null;
}

const server = Bun.serve({
    hostname: "127.0.0.1",
    port: Number(process.env["PORT"] ?? 3001),
    async fetch(request) {
        const path = normalize(decodeURIComponent(new URL(request.url).pathname));
        const file = path.includes("..") ? null : await find(path);

        return file
            ? new Response(file)
            : new Response(Bun.file(join(root, "404.html")), {status: 404});
    },
});

console.log(`The site is at ${server.url}`);
