import {File, Link, PencilToSquare, PlayFill, SquareCheck} from "@gravity-ui/icons";

import {Landscape} from "@/demos/landscape";
import {StaticBlocks} from "@/editor/block-row";
import {makeBlocks} from "@/editor/blocks";

/** A picture made of real blocks. */
export function blocksPicture(...parts: Parameters<typeof makeBlocks>) {
    const blocks = makeBlocks(...parts);

    return function Picture() {
        return <StaticBlocks blocks={blocks} />;
    };
}

/** Grey lines in place of text. */
function Lines({widths}: {widths: string[]}) {
    return widths.map((width, index) => (
        <span
            key={index}
            className="my-1.5 block h-1.5 rounded-full bg-(--tars-line)"
            style={{width}}
        />
    ));
}

const CHIP = "rounded bg-(--tars-fill) px-1.5 py-0.5";
const BOX = "rounded-md border border-(--tars-line) bg-(--tars-popover)";

export const TextStylesPicture = () => (
    <p className="text-center text-base">
        <b>Bold</b>, <i>italic</i>, <u>underlined</u> and{" "}
        <code className={`${CHIP} text-[0.85em]`}>code</code>
    </p>
);

export const ColoursPicture = () => (
    <div className="grid grid-cols-5 gap-2 px-4">
        {["grey", "brown", "orange", "yellow", "green", "blue", "purple", "pink", "red"].map(
            (tint) => (
                <span
                    key={tint}
                    className="grid aspect-square place-content-center rounded-md font-semibold"
                    style={{
                        background: `color-mix(in oklab, var(--tint-${tint}) 22%, transparent)`,
                        color: `var(--tint-${tint})`,
                    }}
                >
                    A
                </span>
            ),
        )}
    </div>
);

export const ColumnsPicture = () => (
    <div className="flex gap-3">
        {[0, 1].map((column) => (
            <div key={column} className="flex-1">
                <p className="font-semibold">{column ? "Car" : "Train"}</p>
                <Lines widths={column ? ["70%", "95%", "60%"] : ["95%", "80%", "40%"]} />
            </div>
        ))}
    </div>
);

export const TablePicture = () => (
    <table className="w-full border-collapse text-xs">
        <tbody>
            {[
                ["", "Train", "Car"],
                ["Time", "4 h", "5 h"],
                ["Price", "€39", "€60"],
            ].map((row, index) => (
                <tr
                    key={row[0]}
                    className={index === 0 ? "bg-(--tars-fill) font-semibold" : undefined}
                >
                    {row.map((cell) => (
                        <td key={cell} className="border border-(--tars-line) px-2 py-1">
                            {cell}
                        </td>
                    ))}
                </tr>
            ))}
        </tbody>
    </table>
);

export const ContentsPicture = () => (
    <div className="flex flex-col gap-1 text-(--tars-faint) underline underline-offset-4">
        <span>Before we go</span>
        <span className="ps-4">Papers</span>
        <span className="ps-4">Clothes</span>
        <span>On the way</span>
    </div>
);

export const ImagePicture = () => <Landscape className="w-full rounded-lg" />;

export const SoundPicture = () => (
    <div className={`${BOX} flex items-center gap-2 p-2.5`}>
        <PlayFill className="size-4" />
        <span className="h-1 flex-1 rounded-full bg-linear-to-r from-(--tars-mark) from-40% to-(--tars-selected) to-40%" />
        <span className="text-xs">1:05</span>
    </div>
);

export const FilePicture = () => (
    <div className={`${BOX} flex items-center gap-2 p-2.5`}>
        <File className="size-4" /> Tickets.pdf
        <span className="text-xs text-(--tars-faint)">84 KB</span>
    </div>
);

export const WebPicture = () => (
    <div className={`${BOX} overflow-hidden`}>
        <Landscape className="h-14 w-full" />
        <p className="px-2.5 pt-2 font-medium">A harbour walk</p>
        <p className="flex items-center gap-1 px-2.5 pb-2 text-xs text-(--tars-faint)">
            <Link className="size-3" /> example.com
        </p>
    </div>
);

export const DrawingPicture = () => (
    <svg
        fill="none"
        stroke="currentColor"
        strokeLinecap="round"
        strokeWidth="2"
        viewBox="0 0 200 100"
    >
        <path d="M12 24c22-4 48-3 56 0 2 12 1 24 0 34-18 2-40 2-56 0-2-12-1-24 0-34M76 42c16-8 30-8 44 0m-8-8 9 8-11 5" />
        <path
            d="M160 18c18 0 30 11 30 25s-12 25-30 25-30-11-30-25 13-26 31-24"
            stroke="var(--tars-mark)"
        />
        <path d="M28 82c8-7 12 7 20 0s12 7 20 0 12 7 20 0" />
    </svg>
);

export const CodePicture = () => (
    <pre className="rounded-md bg-(--tars-fill) p-3 font-mono text-xs leading-5">
        <span style={{color: "var(--tint-purple)"}}>for</span> name{" "}
        <span style={{color: "var(--tint-purple)"}}>in</span> names {"{\n"}
        {"  "}greet(<span style={{color: "var(--tint-green)"}}>&quot;Hi&quot;</span>);{"\n}"}
    </pre>
);

export const EquationPicture = () => (
    <p className="text-center font-serif text-2xl italic">
        A = πr<sup className="text-sm">2</sup>
    </p>
);

export const MermaidPicture = () => (
    <div className="flex items-center justify-center text-xs">
        {["Idea", "Draft", "Done"].map((step, index) => (
            <span key={step} className="flex items-center">
                {index > 0 ? <span className="px-1">→</span> : null}
                <span className={`${BOX} px-2 py-1`}>{step}</span>
            </span>
        ))}
    </div>
);

export const MentionPicture = () => (
    <p className="text-center leading-7">
        See <span className={CHIP}>Trip plan</span>
        <br />
        Call Sam <span className={CHIP}>@Tomorrow</span>
    </p>
);

export const TagsPicture = () => (
    <div className="flex flex-wrap justify-center gap-1.5">
        {["#trip", "#idea", "#call", "#read-later"].map((tag) => (
            <span key={tag} className="rounded-full bg-(--tars-selected) px-2.5 py-0.5">
                {tag}
            </span>
        ))}
    </div>
);

export const EmojiPicture = () => (
    <p className="text-center text-2xl tracking-[0.2em]">😀🎉🌊☕🚲</p>
);

export const SyncedPicture = () => (
    <div className="flex gap-2">
        {[0, 1].map((place) => (
            <div key={place} className="flex-1 rounded-md p-2 ring-1 ring-(--tars-mark)">
                <Lines widths={["90%", "100%", "55%"]} />
            </div>
        ))}
    </div>
);

export const ButtonPicture = () => (
    <div className="flex flex-col items-center gap-2">
        <span className={`${BOX} flex items-center gap-1.5 px-3 py-1.5 font-medium shadow-sm`}>
            <SquareCheck className="size-3.5" /> New morning
        </span>
        <span className="flex items-center gap-1 text-xs text-(--tars-faint)">
            <PencilToSquare className="size-3" /> adds 3 to-dos
        </span>
    </div>
);
