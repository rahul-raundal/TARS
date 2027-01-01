// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type * as PageTree from "fumadocs-core/page-tree";
import type {ReactNode} from "react";

import {Bars, Xmark} from "@gravity-ui/icons";
import {TreeContextProvider} from "fumadocs-ui/contexts/tree";

import {Logo} from "@/components/logo";

import {AppearancePill} from "./appearance-pill";
import {LayoutBody} from "./layout-body";
import {SearchButton} from "./search-button";
import {Sidebar, SidebarContent, SidebarDrawer, SidebarTrigger, SidebarViewport} from "./sidebar";
import {SidebarNav} from "./sidebar-nav";

// Brings the link of this page into view before the page is painted.
const SIDEBAR_SCROLL_SCRIPT = `(() => {
  const viewport = document.querySelector("#nd-sidebar [data-docs-sidebar-viewport]");
  const link = viewport && viewport.querySelector('a[data-active="true"]');

  if (!link) return;

  const box = viewport.getBoundingClientRect();
  const rect = link.getBoundingClientRect();

  if (rect.top >= box.top && rect.bottom <= box.bottom) return;
  viewport.scrollTop += rect.top - box.top - (box.height - rect.height) / 2;
})();`;

const ICON_BUTTON =
    "docs-pill docs-pill-segment inline-flex size-8 items-center justify-center [&_svg]:size-4";

export function DocsLayout({children, tree}: {children: ReactNode; tree: PageTree.Root}) {
    return (
        <TreeContextProvider tree={tree}>
            <Sidebar>
                <LayoutBody>
                    <SidebarContent>
                        <div className="flex h-8 items-center px-3">
                            <Logo />
                        </div>
                        <SidebarViewport>
                            <SidebarNav />
                        </SidebarViewport>
                    </SidebarContent>
                    <script dangerouslySetInnerHTML={{__html: SIDEBAR_SCROLL_SCRIPT}} />

                    <SidebarDrawer>
                        <div className="flex h-8 items-center px-2">
                            <Logo />
                        </div>
                        <SidebarTrigger
                            aria-label="Close the menu"
                            className={`${ICON_BUTTON} absolute end-3 top-4`}
                        >
                            <Xmark />
                        </SidebarTrigger>
                        <SidebarViewport>
                            <SidebarNav />
                        </SidebarViewport>
                        <div className="flex px-1 pb-4">
                            <AppearancePill />
                        </div>
                    </SidebarDrawer>

                    <header
                        className="sticky top-(--fd-docs-row-1) z-30 flex h-14 items-center gap-2 bg-background px-4 [grid-area:header] md:hidden max-md:layout:[--fd-header-height:--spacing(14)]"
                        id="nd-subnav"
                    >
                        <div className="flex min-w-0 flex-1 items-center">
                            <Logo />
                        </div>
                        <SearchButton />
                        <SidebarTrigger aria-label="Open the menu" className={ICON_BUTTON}>
                            <Bars />
                        </SidebarTrigger>
                    </header>

                    {/* Stays above the page while it scrolls. The page fades out below it. */}
                    <div
                        className="sticky top-(--fd-docs-row-2) z-30 col-[2/-1] row-[3] flex h-[72px] items-center justify-end gap-2 self-start bg-background pe-10 after:pointer-events-none after:absolute after:inset-x-0 after:top-full after:h-4 after:bg-linear-to-b after:from-background after:to-transparent max-xl:row-[2] max-md:hidden"
                        id="nd-nav-actions"
                    >
                        <SearchButton showKeys />
                        <AppearancePill />
                    </div>

                    {children}
                </LayoutBody>
            </Sidebar>
        </TreeContextProvider>
    );
}
