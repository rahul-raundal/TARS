import type {ClassValue} from "clsx";

import clsx from "clsx";
import {twMerge} from "tailwind-merge";

/** Joins class names. Later Tailwind classes win over earlier ones. */
export function cn(...classes: ClassValue[]) {
    return twMerge(clsx(classes));
}
