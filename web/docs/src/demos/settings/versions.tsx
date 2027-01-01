"use client";

import {useState} from "react";

import {DemoButton} from "@/demos/demo-button";

interface Version {
    readonly lines: readonly string[];
    readonly when: string;
}

const START: readonly Version[] = [
    {
        lines: ["Roast tomatoes, garlic and an onion.", "Add a little cream."],
        when: "1 Jan 2027 10:20",
    },
    {
        lines: [
            "Roast tomatoes, garlic and an onion.",
            "Blend them with vegetable stock.",
            "Serve with bread.",
        ],
        when: "31 Dec 2026 18:10",
    },
    {
        lines: ["Buy tomatoes, garlic and an onion."],
        when: "31 Dec 2026 17:50",
    },
];

/** The older versions of a note, and a way back. */
export function VersionsDemo() {
    const [now, setNow] = useState<readonly string[]>([
        "Roast tomatoes, garlic and an onion.",
        "Serve cold?",
    ]);
    const [versions, setVersions] = useState(START);
    const [shown, setShown] = useState(1);
    const [isOpen, setIsOpen] = useState(true);
    const version = versions[shown];
    const lines = isOpen ? (version?.lines ?? now) : now;

    return (
        <div className="tars-paper grid gap-5 p-3! text-[13px] md:grid-cols-[1fr_220px]">
            <div className="min-h-40 px-2 pt-1 text-[15px]">
                <p className="tars-heading text-2xl">Tomato soup</p>
                <div aria-live="polite" className="pt-2">
                    {lines.map((line) => (
                        <p key={line} className="py-0.5">
                            {line}
                        </p>
                    ))}
                </div>
            </div>
            <div className="min-h-60 border-(--tars-line) md:border-s md:ps-3">
                {isOpen ? (
                    <div
                        aria-label="Version History"
                        className="flex flex-col gap-0.5"
                        role="group"
                    >
                        <p className="pb-1 font-semibold">Version History</p>
                        {versions.map(({when}, index) => (
                            <DemoButton
                                key={when}
                                aria-pressed={index === shown}
                                className="justify-start"
                                onClick={() => setShown(index)}
                            >
                                {when}
                            </DemoButton>
                        ))}
                        <p className="py-2 text-xs text-(--tars-faint)">
                            To bring back only a part, select it and copy it.
                        </p>
                        <DemoButton
                            className="bg-(--tars-button) text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85"
                            onClick={() => {
                                if (!version) return;
                                // What was there is a version too, so nothing is lost.
                                if (!versions.some(({lines}) => lines === now)) {
                                    setVersions([
                                        {lines: now, when: "1 Jan 2027 10:42"},
                                        ...versions,
                                    ]);
                                }
                                setNow(version.lines);
                                setIsOpen(false);
                            }}
                        >
                            Restore This Version
                        </DemoButton>
                    </div>
                ) : (
                    <DemoButton
                        onClick={() => {
                            setShown(0);
                            setIsOpen(true);
                        }}
                    >
                        Version history
                    </DemoButton>
                )}
            </div>
        </div>
    );
}
