import {ArrowRight} from "@gravity-ui/icons";
import Link from "next/link";

import {DemoFrame} from "@/components/demo/demo-frame";
import {Logo} from "@/components/logo";
import {AppearancePill} from "@/components/shell/appearance-pill";
import {SearchButton} from "@/components/shell/search-button";
import {SiteFooter} from "@/components/shell/site-footer";
import {TarsWindow} from "@/components/window/tars-window";

const LINK =
    "inline-flex h-10 items-center gap-2 rounded-full px-5 text-sm font-medium transition-opacity hover:opacity-85";

export default function Home() {
    return (
        <>
            <div className="mx-auto flex w-full max-w-[1200px] flex-1 flex-col px-5 pb-20 md:px-10">
                <header className="flex h-[72px] items-center justify-between">
                    <Logo />
                    <div className="flex items-center gap-2">
                        <SearchButton />
                        <AppearancePill />
                    </div>
                </header>
                <main className="flex flex-col items-center">
                    <h1 className="docs-title pt-14 text-center text-[clamp(40px,7vw,68px)] leading-[1.04] font-semibold tracking-[-0.04em] text-balance md:pt-20">
                        Your notes.
                        <span className="block text-(--docs-fg-faint)">On your computer.</span>
                    </h1>
                    <p className="max-w-[520px] pt-6 text-center text-lg leading-7 text-balance text-(--docs-fg-muted)">
                        Blocks, databases, drawings and a graph of it all, in one Windows app. No
                        account, and nothing to sign up for.
                    </p>
                    <div className="flex flex-wrap justify-center gap-3 pt-8">
                        <Link className={`${LINK} bg-foreground text-background`} href="/docs">
                            Read the docs
                        </Link>
                        <Link className={`${LINK} bg-(--docs-control)`} href="/docs/blocks">
                            Browse blocks
                            <ArrowRight className="size-4" />
                        </Link>
                    </div>
                    <div className="w-full pt-14 md:pt-20">
                        <DemoFrame stageClassName="overflow-visible p-3 sm:p-10">
                            <TarsWindow />
                        </DemoFrame>
                        <p className="pt-4 text-center text-sm text-(--docs-fg-muted)">
                            Try it: open a note, tick a box, or type{" "}
                            <code className="font-mono">/</code> in an empty line.
                        </p>
                    </div>
                </main>
            </div>
            <SiteFooter />
        </>
    );
}
