import type {Block, Blocks} from "./blocks";
import type {CSSProperties, ReactNode} from "react";

import {ChevronRight} from "@gravity-ui/icons";

import {numberLabel, numberOf} from "./blocks";

const BULLETS = ["•", "◦", "▪"];

interface MarkerProps {
    blocks: Blocks;
    index: number;
    onCheck?: (checked: boolean) => void;
    onFold?: (open: boolean) => void;
}

/** What is in front of the text: a bullet, number, box, arrow or icon. */
function Marker({blocks, index, onCheck, onFold}: MarkerProps) {
    const block = blocks[index];

    switch (block?.kind) {
        case "bullet":
            return <span className="ed-marker">{BULLETS[block.depth % BULLETS.length]}</span>;
        case "number":
            return (
                <span className="ed-marker">
                    {numberLabel(numberOf(blocks, index), block.depth)}
                </span>
            );
        case "todo":
            return (
                <span className="ed-marker">
                    <input
                        aria-label={`Done: ${block.text || "empty to-do"}`}
                        checked={block.checked}
                        className="ed-tick"
                        readOnly={!onCheck}
                        tabIndex={onCheck ? undefined : -1}
                        type="checkbox"
                        onChange={({target}) => onCheck?.(target.checked)}
                    />
                </span>
            );
        case "toggle":
            return (
                <span className="ed-marker">
                    <button
                        aria-expanded={block.open}
                        aria-label={`Show what is in: ${block.text || "empty toggle"}`}
                        className="ed-fold"
                        tabIndex={onFold ? undefined : -1}
                        type="button"
                        onClick={() => onFold?.(!block.open)}
                    >
                        <ChevronRight />
                    </button>
                </span>
            );
        case "callout":
            return <span className="ed-marker">💡</span>;
        default:
            return null;
    }
}

interface BlockRowProps extends MarkerProps {
    block: Block;
    children: ReactNode;
}

/** One block: what is in front, and its text as `children`. */
export function BlockRow({block, children, ...marker}: BlockRowProps) {
    return (
        <li
            className="ed-block"
            data-block={block.id}
            data-done={block.checked || undefined}
            data-kind={block.kind}
            style={{"--depth": block.depth} as CSSProperties}
        >
            {block.kind === "divider" ? (
                <span aria-label="Divider" className="ed-rule" role="separator" />
            ) : (
                <>
                    <Marker {...marker} />
                    {children}
                </>
            )}
        </li>
    );
}

/** Blocks that are only looked at. */
export function StaticBlocks({blocks}: {blocks: Blocks}) {
    return (
        <ul className="ed-blocks">
            {blocks.map((block, index) => (
                <BlockRow key={block.id} block={block} blocks={blocks} index={index}>
                    <span className="min-w-0 flex-1">
                        <span
                            className={
                                block.checked ? "text-(--tars-faint) line-through" : undefined
                            }
                        >
                            {block.text}
                        </span>
                    </span>
                </BlockRow>
            ))}
        </ul>
    );
}
