import type {ComponentType, SVGProps} from "react";

import {
    Calendar,
    ChartColumn,
    LayoutCells,
    LayoutColumns3,
    LayoutHeaderCells,
    LayoutList,
    ListCheck,
    ListTimeline,
} from "@gravity-ui/icons";

export type ViewIcon = ComponentType<SVGProps<SVGSVGElement>>;

export type ViewName =
    "Board" | "Calendar" | "Chart" | "Form" | "Gallery" | "List" | "Table" | "Timeline";

/** The layouts of a view, as the app names them. */
export const VIEW_ICONS: Record<ViewName, ViewIcon> = {
    Board: LayoutColumns3,
    Calendar,
    Chart: ChartColumn,
    Form: ListCheck,
    Gallery: LayoutCells,
    List: LayoutList,
    Table: LayoutHeaderCells,
    Timeline: ListTimeline,
};
