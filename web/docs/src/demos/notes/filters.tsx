"use client";

import type {Matching, Rule} from "@/notes/organise";

import {Plus, Xmark} from "@gravity-ui/icons";
import {useState} from "react";

import {Pick} from "@/database/menu";
import {DemoButton} from "@/demos/demo-button";
import {
    CHECKLISTS,
    MATCHING,
    NO_TAGS,
    RANGES,
    clickTag,
    fitsRules,
    fitsTags,
    sortNotes,
} from "@/notes/organise";
import {FoundNotes, countNotes} from "@/notes/rows";
import {NOTES, TODAY} from "@/notes/sample";
import {cn} from "@/utils/cn";

const TAGS = [...new Set(NOTES.flatMap(({tags}) => tags))].toSorted();

/** Every kind of rule, as it is when it is added. */
const RULES: readonly Rule[] = [
    {kind: "Tag", value: TAGS[0] ?? ""},
    {kind: "Untagged notes only"},
    {kind: "Date created", value: "Last 7 days"},
    {kind: "Date edited", value: "Last 7 days"},
    {kind: "Checklists", value: "Has a checklist"},
    {kind: "Pinned notes only"},
];

interface RuleValueProps {
    onChange: (rule: Rule) => void;
    rule: Rule;
}

function RuleValue({onChange, rule}: RuleValueProps) {
    const label = `${rule.kind}: value`;

    switch (rule.kind) {
        case "Tag":
            return (
                <Pick
                    label={label}
                    names={TAGS.map((tag) => ({id: tag, name: `#${tag}`}))}
                    picked={rule.value}
                    onPick={(value) => onChange({...rule, value})}
                />
            );
        case "Date created":
        case "Date edited":
            return (
                <Pick
                    label={label}
                    names={RANGES}
                    picked={rule.value}
                    onPick={(value) => onChange({...rule, value})}
                />
            );
        case "Checklists":
            return (
                <Pick
                    label={label}
                    names={CHECKLISTS}
                    picked={rule.value}
                    onPick={(value) => onChange({...rule, value})}
                />
            );
        case "Untagged notes only":
        case "Pinned notes only":
            return null;
    }
}

/** The form of a smart folder, with the notes that fit its rules. */
export function SmartFolderDemo() {
    const [matching, setMatching] = useState<Matching>("all");
    const [rules, setRules] = useState<readonly Rule[]>([
        {kind: "Tag", value: "trip"},
        {kind: "Date edited", value: "Last 7 days"},
    ]);
    const found = sortNotes(
        NOTES.filter((note) => fitsRules(rules, matching, note, TODAY)),
        "Date Edited",
    );
    const change = (index: number, rule: Rule) => setRules(rules.with(index, rule));

    return (
        <div className="tars-paper flex flex-col gap-2 text-[13px]">
            <div className="flex flex-wrap items-center gap-2">
                Show notes that match
                <Pick
                    label="How many rules have to match"
                    names={MATCHING}
                    picked={matching}
                    onPick={setMatching}
                />
                of these rules:
            </div>
            {rules.map((rule, index) => (
                <div key={index} className="flex flex-wrap items-center gap-2">
                    <Pick
                        label={`Rule ${index + 1}`}
                        names={RULES.map(({kind}) => kind)}
                        picked={rule.kind}
                        onPick={(kind) => {
                            const next = RULES.find((rule) => rule.kind === kind);

                            if (next) change(index, next);
                        }}
                    />
                    <RuleValue rule={rule} onChange={(rule) => change(index, rule)} />
                    <DemoButton
                        aria-label="Remove this rule"
                        title="Remove this rule"
                        onClick={() => setRules(rules.toSpliced(index, 1))}
                    >
                        <Xmark />
                    </DemoButton>
                </div>
            ))}
            <DemoButton
                className="self-start"
                disabled={rules.length >= 6}
                onClick={() => setRules([...rules, {kind: "Tag", value: TAGS[0] ?? ""}])}
            >
                <Plus aria-hidden /> Add Rule
            </DemoButton>
            <div className="border-t border-(--tars-line) pt-2">
                <p aria-live="polite" className="px-2.5 pb-1 text-xs text-(--tars-faint)">
                    {rules.length === 0 ? "Add at least one rule." : countNotes(found.length)}
                </p>
                {rules.length > 0 ? <FoundNotes notes={found} /> : null}
            </div>
        </div>
    );
}

/** The tags of the sidebar, which can be picked and left out. */
export function TagFilterDemo() {
    const [filter, setFilter] = useState({...NO_TAGS, with: ["trip"]} as typeof NO_TAGS);
    const isEmpty = filter.with.length === 0 && filter.without.length === 0;
    const found = sortNotes(
        NOTES.filter(({tags}) => isEmpty || fitsTags(filter, tags)),
        "Date Edited",
    );
    const name = [
        ...filter.with.map((tag) => `#${tag}`),
        ...filter.without.map((tag) => `not #${tag}`),
    ].join(" ");

    return (
        <div className="tars-paper flex flex-col gap-3 text-[13px]">
            <div>
                <div className="flex min-h-7 items-center justify-between">
                    <p className="uppercase-look text-xs font-semibold text-(--tars-faint)">Tags</p>
                    {filter.with.length > 1 ? (
                        <DemoButton
                            onClick={() =>
                                setFilter({
                                    ...filter,
                                    matching: filter.matching === "all" ? "any" : "all",
                                })
                            }
                        >
                            {filter.matching === "all" ? "All selected" : "Any selected"}
                        </DemoButton>
                    ) : null}
                </div>
                <div className="flex flex-wrap gap-1.5 pt-1">
                    {TAGS.map((tag) => {
                        const isOut = filter.without.includes(tag);

                        return (
                            <button
                                key={tag}
                                aria-label={isOut ? `Not #${tag}` : undefined}
                                aria-pressed={filter.with.includes(tag)}
                                className={cn(
                                    "cursor-pointer rounded-full border border-(--tars-line) bg-(--tars-fill) px-2.5 py-0.5 aria-pressed:bg-(--tars-selected)",
                                    isOut && "text-(--tars-faint) line-through",
                                )}
                                type="button"
                                onClick={() => setFilter(clickTag(filter, tag))}
                            >
                                #{tag}
                            </button>
                        );
                    })}
                </div>
            </div>
            <div className="border-t border-(--tars-line) pt-2">
                <p aria-live="polite" className="px-2.5 pb-1">
                    <span className="font-semibold">{isEmpty ? "All Notes" : name}</span>
                    <span className="ps-2 text-xs text-(--tars-faint)">
                        {countNotes(found.length)}
                    </span>
                </p>
                <FoundNotes notes={found} />
            </div>
        </div>
    );
}
