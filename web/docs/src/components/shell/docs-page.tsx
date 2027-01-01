// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type {TOCItemType} from "fumadocs-core/toc";
import type {ReactNode} from "react";

import {TOCProvider, TOCScrollArea} from "fumadocs-ui/components/toc";

import {ActiveHeadingProvider} from "./active-heading";
import {
    PageFooter,
    PageNavButtons,
    PageTOCPopover,
    PageTOCPopoverContent,
    PageTOCPopoverTrigger,
} from "./page-client";
import {TOCItems} from "./toc-items";

interface DocsPageProps {
    children: ReactNode;
    description?: string;
    title: string;
    toc: TOCItemType[];
}

/** A page with its title, its text and the list of its headings. */
export function DocsPage({children, description, title, toc}: DocsPageProps) {
    return (
        <TOCProvider toc={toc}>
            <ActiveHeadingProvider toc={toc}>
                {toc.length > 0 ? (
                    <PageTOCPopover>
                        <PageTOCPopoverTrigger />
                        <PageTOCPopoverContent>
                            <TOCScrollArea>
                                <TOCItems />
                            </TOCScrollArea>
                        </PageTOCPopoverContent>
                    </PageTOCPopover>
                ) : null}
                <article
                    className="flex min-w-0 flex-col gap-4 px-5 pt-8 pb-16 [grid-area:main] md:px-8 md:pt-4 xl:pt-22"
                    id="nd-page"
                >
                    <section className="mb-6 flex flex-col gap-3">
                        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
                            <h1 className="docs-title text-[30px] leading-9 font-semibold tracking-[-0.022em] text-foreground">
                                {title}
                            </h1>
                            <PageNavButtons />
                        </div>
                        {description ? (
                            <p className="max-w-[560px] text-base leading-6 text-(--docs-fg-muted)">
                                {description}
                            </p>
                        ) : null}
                    </section>
                    <div className="prose flex-1">{children}</div>
                    <PageFooter />
                </article>
                {toc.length > 0 ? (
                    <nav
                        aria-labelledby="toc-title"
                        className="sticky top-(--fd-docs-row-3) flex h-[calc(var(--fd-docs-height)-var(--fd-docs-row-3))] w-(--fd-toc-width) flex-col gap-1 ps-4 pe-5 pt-[96px] pb-2 [grid-area:toc] max-xl:hidden xl:layout:[--fd-toc-width:var(--docs-toc-width)]"
                        id="nd-toc"
                    >
                        <h2
                            className="text-[13px] leading-[18px] font-medium text-(--docs-fg-subtle)"
                            id="toc-title"
                        >
                            On this page
                        </h2>
                        <TOCScrollArea>
                            <TOCItems />
                        </TOCScrollArea>
                    </nav>
                ) : null}
            </ActiveHeadingProvider>
        </TOCProvider>
    );
}
