/**
 * Next.js 16.4 exports the data for links as `__next.docs/$oc$slug/__PAGE__.txt` on Windows,
 * as it only replaces `/` and not `\`. The browser asks for `__next.docs.$oc$slug.__PAGE__.txt`.
 * This moves the files there. On other systems there is nothing to move.
 */

import {readdir, rename, rm} from "node:fs/promises";
import {join, relative, sep} from "node:path";

const OUT = join(import.meta.dir, "..", "out");

const entries = await readdir(OUT, {recursive: true, withFileTypes: true});
const folders = entries
    .filter((entry) => entry.isDirectory() && entry.name.startsWith("__next."))
    .map(({name, parentPath}) => join(parentPath, name));

for (const folder of folders) {
    const files = await readdir(folder, {recursive: true, withFileTypes: true});

    for (const file of files) {
        if (!file.isFile()) continue;
        const path = join(file.parentPath, file.name);

        await rename(path, `${folder}.${relative(folder, path).replaceAll(sep, ".")}`);
    }
    await rm(folder, {recursive: true});
}
