import type {ReactNode} from "react";

import {
    ArrowDownToLine,
    BookOpen,
    Cubes3,
    Grip,
    Keyboard,
    LayoutSideContentLeft,
    Palette,
    Rocket,
} from "@gravity-ui/icons";

const ICONS: Record<string, ReactNode> = {
    blocks: <Cubes3 />,
    handle: <Grip />,
    install: <ArrowDownToLine />,
    introduction: <BookOpen />,
    keyboard: <Keyboard />,
    looks: <Palette />,
    start: <Rocket />,
    window: <LayoutSideContentLeft />,
};

/** The icon that a page names in its first lines. */
export function pageIcon(name: string | undefined) {
    if (name === undefined) return undefined;
    const icon = ICONS[name];

    if (!icon) throw new Error(`There is no page icon called "${name}".`);

    return icon;
}
