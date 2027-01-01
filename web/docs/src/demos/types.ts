import type {ComponentType} from "react";

/** One way to do something in an example. */
export type DemoKey = {does: string} & ({press: string} | {type: string} | {click: string});

export interface DemoInfo {
    Component: ComponentType;
    keys: readonly DemoKey[];
    /** For examples that need more than the width of a line of text. */
    wide?: boolean;
}
