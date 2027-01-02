import {Display, HardDrive, LogoGithub, PersonXmark} from "@gravity-ui/icons";
import Link from "next/link";

import {FooterSearch} from "./footer-search";

const REPOSITORY = "https://github.com/rahul-raundal/TARS";

const COLUMNS = [
    {
        links: [
            {href: "/docs/install", text: "Install"},
            {href: "/docs/first-note", text: "Your first note"},
            {href: "/docs/window", text: "The window"},
            {href: "/docs/looks", text: "Looks"},
            {href: "/docs/shortcuts", text: "Shortcuts"},
            {href: "/docs/settings/import", text: "Bring your notes"},
        ],
        title: "Start",
    },
    {
        links: [
            {href: "/docs/blocks", text: "All blocks"},
            {href: "/docs/databases", text: "Databases"},
            {href: "/docs/databases/formulas", text: "Formulas"},
            {href: "/docs/blocks/drawing", text: "Drawings"},
            {href: "/docs/notes/note-templates", text: "Templates"},
        ],
        title: "Write",
    },
    {
        links: [
            {href: "/docs/notes/folders", text: "Folders"},
            {href: "/docs/find/links", text: "Links"},
            {href: "/docs/find/graph", text: "The graph"},
            {href: "/docs/plan/calendars", text: "Calendars"},
            {href: "/docs/plan/reminders", text: "Reminders"},
        ],
        title: "Organise",
    },
] as const;

const FACTS = [
    {Icon: Display, text: "Windows 10 and 11"},
    {Icon: HardDrive, text: "Notes on your computer"},
    {Icon: PersonXmark, text: "No account needed"},
] as const;

const LAST_LINKS = [
    {href: "/docs/settings/your-data", text: "Your data"},
    {href: "/docs/settings/export", text: "Export"},
    {href: "/docs/settings/help", text: "Help"},
] as const;

/** The sign of Tars in one colour: three notes and the lines between them. */
function Sign() {
    return (
        <svg aria-hidden className="h-10 w-11" viewBox="50 56 156 152">
            <path
                d="M78 84h100M128 84v96"
                fill="none"
                stroke="currentColor"
                strokeLinecap="round"
                strokeWidth="9"
            />
            <g fill="currentColor">
                <circle cx="78" cy="84" r="25" />
                <circle cx="178" cy="84" r="25" />
                <circle cx="128" cy="180" r="25" />
            </g>
        </svg>
    );
}

/** The end of every page: where to go next, above a landscape in the colours of the look. */
export function SiteFooter() {
    return (
        <footer className="site-footer" id="site-footer">
            <div className="site-footer-top">
                <div className="site-footer-brand">
                    <Link aria-label="Tars, start page" className="site-footer-name" href="/">
                        <Sign />
                        <span>Tars</span>
                    </Link>
                    <p className="site-footer-text max-w-[15rem]">
                        A quiet place for your notes, and for the lines between them.
                    </p>
                    <ul className="mt-5 flex flex-col gap-2">
                        {FACTS.map(({Icon, text}) => (
                            <li key={text} className="flex items-center gap-3.5">
                                <Icon aria-hidden className="size-4 shrink-0" />
                                {text}
                            </li>
                        ))}
                    </ul>
                    <a
                        className="mt-7 inline-flex items-center gap-3.5"
                        href={REPOSITORY}
                        rel="noreferrer"
                    >
                        <LogoGithub aria-hidden className="size-5" />
                        Code on GitHub
                    </a>
                </div>
                <nav aria-label="More pages" className="site-footer-columns">
                    {COLUMNS.map(({links, title}) => (
                        <div key={title}>
                            <h2 className="site-footer-title">{title}</h2>
                            <ul className="flex flex-col gap-2">
                                {links.map(({href, text}) => (
                                    <li key={href}>
                                        <Link href={href}>{text}</Link>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    ))}
                </nav>
                <div className="site-footer-find">
                    <h2 className="site-footer-title">Find an answer</h2>
                    <p className="site-footer-text">Every page, block and key, in one search.</p>
                    <FooterSearch />
                </div>
                <ul className="site-footer-last">
                    {LAST_LINKS.map(({href, text}) => (
                        <li key={href}>
                            <Link href={href}>{text}</Link>
                        </li>
                    ))}
                </ul>
            </div>
            <div aria-hidden className="site-footer-land" />
        </footer>
    );
}
