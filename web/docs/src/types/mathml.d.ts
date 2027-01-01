import type {HTMLAttributes} from "react";

/** React draws MathML but has no types for it. These are the parts that the examples use. */
type MathTag = "mfrac" | "mi" | "mn" | "mo" | "mrow" | "msqrt" | "msup" | "munderover";

declare module "react" {
    namespace JSX {
        interface IntrinsicElements extends Record<MathTag, HTMLAttributes<MathMLElement>> {
            math: HTMLAttributes<MathMLElement> & {display?: "block" | "inline"};
        }
    }
}
