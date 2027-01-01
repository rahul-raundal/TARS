import type {Blocks} from "@/editor/blocks";

import {Editor} from "@/editor/editor";

interface PaperProps {
    blocks: Blocks;
    label: string;
    placeholder?: string;
    sort?: boolean;
}

/** A piece of a note that can be edited. */
export function Paper({blocks, ...editor}: PaperProps) {
    return (
        <div className="tars-paper">
            <Editor start={blocks} {...editor} />
        </div>
    );
}
