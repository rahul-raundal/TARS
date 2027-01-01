import Link from "next/link";

/** The icon and name of Tars. Goes to the start page. */
export function Logo() {
    return (
        <Link
            aria-label="Tars, start page"
            className="inline-flex shrink-0 items-center gap-2 text-foreground"
            href="/"
        >
            {/* eslint-disable-next-line @next/next/no-img-element -- a small SVG needs no resizing */}
            <img alt="" className="size-6" height={24} src="/tars.svg" width={24} />
            <span className="text-lg leading-none font-semibold tracking-tight">Tars</span>
        </Link>
    );
}
