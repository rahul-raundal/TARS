# Tars documentation

The website for people who use Tars. It is made with [Bun](https://bun.sh), [Next.js](https://nextjs.org), [Fumadocs](https://fumadocs.dev), [Tailwind](https://tailwindcss.com) and [HeroUI](https://heroui.com).

## Start

```powershell
bun install --ignore-scripts
bun dev
```

## Commands

| Command         | What it does                                                        |
| --------------- | ------------------------------------------------------------------- |
| `bun dev`       | Shows the site at http://localhost:3000 while you change it         |
| `bun run build` | Makes the finished site in `out`, as plain files for any web server |
| `bun run start` | Shows the finished site at http://localhost:3001                    |
| `bun run test`  | Tests the editor and the other examples                             |
| `bun run check` | Types, lint, format, tests, build and links. Run it before a commit |

## Where things are

```
content/docs/      the pages, and meta.json with their order
src/app/           routes, and the colours of the site
src/components/    the frame around the pages, the cards of the blocks, the example window
src/database/      the small database that the examples use
src/demos/         the examples, with the keys shown below each
src/editor/        the small editor that the examples use
src/notes/         the notes, the search and the graph that the examples use
src/styles/        the looks, the editor, the database and the frame
tests/             tests for the rules that the examples follow
licenses/          the licence of HeroUI, as the frame is adapted from its documentation
```

## Add a page

1. Write `content/docs/<folder>/<name>.mdx` with a `title` and a `description`. The folders are `notes`, `find`, `blocks`, `databases`, `plan` and `settings`.
2. Add it to `content/docs/meta.json`. Pages that are not listed there are not in the sidebar.
3. For a block, add a card to `src/components/gallery/catalog.tsx`.

The tables in `databases/formula-functions.mdx` come from the app. Run `bun scripts/formula-functions.ts` after a function was added or changed.

## Add an example

1. Write a component in `src/demos`. For blocks that can be edited, use `Paper`.
2. Give it a name and its keys in `src/demos/index.ts`.
3. Show it in a page with `<Demo name="..." />`.

Only show keys that work in the app too. Colours come from the `--tars-*` variables, so that the example fits every look.

## Change the looks and the footer

The site has the four looks of Tars, and Engraving, which is its own and the default. Their colours are in `src/styles/looks.css`, and the two colours that each one gives the footer are in `src/styles/footer.css`.

The landscape in the footer is drawn by code. After a change in `scripts/draw-landscape.ts`, run `bun scripts/draw-landscape.ts`. It writes `public/landscape.png`, which CSS uses as a mask, so that it fits every look.
