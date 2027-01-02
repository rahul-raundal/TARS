import type {ReactNode} from "react";

import {DocsLayout} from "@/components/shell/docs-layout";
import {SiteFooter} from "@/components/shell/site-footer";
import {source} from "@/lib/source";

export default function Layout({children}: {children: ReactNode}) {
    return (
        <>
            <DocsLayout tree={source.getPageTree()}>{children}</DocsLayout>
            <SiteFooter />
        </>
    );
}
