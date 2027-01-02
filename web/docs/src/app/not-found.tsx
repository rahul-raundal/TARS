import Link from "next/link";

import {Logo} from "@/components/logo";
import {SiteFooter} from "@/components/shell/site-footer";

export default function NotFound() {
    return (
        <>
            <main className="flex min-h-[70vh] flex-1 flex-col items-center justify-center gap-5 p-6 text-center">
                <Logo />
                <h1 className="docs-title text-3xl font-semibold">This page doesn’t exist</h1>
                <Link
                    className="docs-pill docs-pill-segment px-4 py-2 text-sm font-medium"
                    href="/docs"
                >
                    Go to the documentation
                </Link>
            </main>
            <SiteFooter />
        </>
    );
}
