"use client";

import type {ReactNode} from "react";

import {RootProvider} from "fumadocs-ui/provider/next";

export function Providers({children}: {children: ReactNode}) {
    return (
        <RootProvider
            search={{options: {type: "static"}}}
            theme={{attribute: ["class", "data-theme"], defaultTheme: "system"}}
        >
            {children}
        </RootProvider>
    );
}
