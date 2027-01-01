import type {KeyboardEvent, ReactNode} from "react";

import type {ViewIcon, ViewName} from "./views";

import {DemoButton} from "@/demos/demo-button";

import {VIEW_ICONS} from "./views";

interface FrameProps<View extends ViewName> {
    children: ReactNode;
    /** Undoes changes, from `useDatabase`. */
    onKeyDown?: (event: KeyboardEvent) => void;
    onView?: (view: View) => void;
    title?: string;
    /** Beside the tabs. */
    tools?: ReactNode;
    view?: View;
    views?: readonly View[];
}

/** What is around the rows of a database: its name, the tabs of its views and the tools. */
export function DatabaseFrame<View extends ViewName>({
    children,
    onKeyDown,
    onView,
    title,
    tools,
    view,
    views = [],
}: FrameProps<View>) {
    return (
        <div
            data-database
            className="tars-paper relative flex flex-col gap-2 text-sm has-data-peek:min-h-84"
            onKeyDown={onKeyDown}
        >
            {title === undefined ? null : <p className="tars-heading text-xl">{title}</p>}
            {views.length > 0 || tools ? (
                <div className="flex flex-wrap items-center gap-1">
                    {views.map((name) => {
                        const Icon: ViewIcon = VIEW_ICONS[name];

                        return (
                            <DemoButton
                                key={name}
                                aria-pressed={name === view}
                                onClick={() => onView?.(name)}
                            >
                                <Icon aria-hidden /> {name}
                            </DemoButton>
                        );
                    })}
                    <span className="flex-1" />
                    {tools}
                </div>
            ) : null}
            {children}
        </div>
    );
}
