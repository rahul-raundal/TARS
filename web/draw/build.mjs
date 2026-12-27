// Packs the page into crates/tars_ui/drawing, which is part of the repository,
// so building Tars doesn't need Node. Run with: npm ci --ignore-scripts && npm run build
import { build } from "esbuild";
import { cp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { gzipSync } from "node:zlib";
import path from "node:path";

const out = path.resolve(import.meta.dirname, "../../crates/tars_ui/drawing");
const fonts = path.resolve(
  import.meta.dirname,
  "node_modules/@excalidraw/excalidraw/dist/prod/fonts",
);

/** Leaves out what Tars doesn't use. It is most of the size. */
const smaller = {
  name: "smaller",
  setup(build) {
    const empty = (args) => ({ path: args.path, namespace: "empty" });
    // Tars is in English.
    build.onResolve({ filter: /\/locales\// }, (args) =>
      /\/locales\/(en-|percentages)/.test(args.path) ? undefined : empty(args),
    );
    // Tars has Mermaid blocks of its own.
    build.onResolve({ filter: /^@excalidraw\/mermaid-to-excalidraw$/ }, empty);
    // Makes fonts smaller for SVG files. Tars only takes PNG.
    build.onResolve({ filter: /\/subset-(shared|worker)\.chunk/ }, empty);
    build.onLoad({ filter: /.*/, namespace: "empty" }, () => ({
      contents: "export default {};",
    }));
  },
};

await rm(out, { recursive: true, force: true });
await mkdir(out, { recursive: true });
const result = await build({
  absWorkingDir: import.meta.dirname,
  entryPoints: { drawing: "main.js" },
  bundle: true,
  minify: true,
  format: "esm",
  target: "chrome120",
  conditions: ["production"],
  define: { "process.env.NODE_ENV": '"production"' },
  outdir: out,
  write: false,
  legalComments: "none",
  external: ["*.woff2"],
  metafile: true,
  logOverride: { "ignored-bare-import": "silent" },
  plugins: [smaller],
});
const style = await build({
  absWorkingDir: import.meta.dirname,
  stdin: {
    contents: '@import "@excalidraw/excalidraw/index.css"; @import "./page.css";',
    loader: "css",
    resolveDir: import.meta.dirname,
  },
  bundle: true,
  minify: true,
  conditions: ["production"],
  external: ["*.woff2"],
  write: false,
});
const pack = (bytes) => gzipSync(bytes, { level: 9 });
const script = result.outputFiles.find((file) => file.path.endsWith(".js"));
await writeFile(path.join(out, "drawing.js.gz"), pack(script.contents));
await writeFile(path.join(out, "drawing.css.gz"), pack(style.outputFiles[0].contents));
const list = [];
// Without Xiaolai, 13 MB for Chinese, for which Windows has a font. Cascadia
// comes with Windows too. Liberation is only for servers.
for (const name of ["Assistant", "ComicShanns", "Excalifont", "Lilita", "Nunito", "Virgil"]) {
  await cp(path.join(fonts, name), path.join(out, "fonts", name), { recursive: true });
  for (const file of (await readdir(path.join(fonts, name))).sort()) {
    list.push(`fonts/${name}/${file}`);
  }
}
await writeFile(
  path.join(out, "fonts.rs"),
  `// Made by web/draw/build.mjs.
[
${list.map((file) => `    ("/${file}", include_bytes!("${file}").as_slice()),\n`).join("")}]
`,
);

// The licences of everything that was packed.
const names = new Set();
for (const input of Object.keys(result.metafile.inputs)) {
  const found = [...input.matchAll(/node_modules\/((?:@[^/]+\/)?[^/]+)/g)].at(-1);
  if (found && !input.startsWith("empty:")) names.add(input.slice(0, found.index) + found[0]);
}
let notice = "The drawing window is made with these packages.\n";
for (const folder of [...names].sort()) {
  const about = JSON.parse(await readFile(path.join(import.meta.dirname, folder, "package.json")));
  const files = await readdir(path.join(import.meta.dirname, folder));
  const file = files.find((name) => /^licen[cs]e/i.test(name));
  // Some only name their licence. Those here are MIT, whose text is in others.
  const licence = file
    ? await readFile(path.join(import.meta.dirname, folder, file), "utf8")
    : `${about.author?.name ?? about.author ?? about.repository?.url ?? about.homepage}`;
  notice += `\n--- ${about.name} ${about.version}: ${JSON.stringify(about.license ?? "not stated")}\n\n${licence.trim()}\n`;
}
notice += await readFile(path.join(import.meta.dirname, "fonts.txt"), "utf8");
await writeFile(path.join(out, "LICENCES.txt"), notice.replaceAll("\r\n", "\n"));
console.log(`script ${script.contents.length} bytes, ${names.size} packages`);
