import {Fragment} from "react";

/** Keys to press, such as `<Keys press="Ctrl+Shift+4" />`. */
export function Keys({press}: {press: string}) {
    return (
        <span className="not-prose inline-flex items-center gap-0.5 align-baseline whitespace-nowrap">
            {(press === "+" ? [press] : press.split("+")).map((key, index) => (
                <Fragment key={key}>
                    {index > 0 ? <span className="sr-only">+</span> : null}
                    <kbd className="inline-flex h-[1.55em] min-w-[1.55em] items-center justify-center rounded-md bg-(--docs-control) px-[0.45em] font-sans text-[0.8em] leading-none font-medium text-(--docs-fg)">
                        {key}
                    </kbd>
                </Fragment>
            ))}
        </span>
    );
}
