"use client";

import type {Piece} from "./read-text";
import type {ReactNode} from "react";

import {Check, Copy} from "@gravity-ui/icons";
import {useState} from "react";

import {Choices, DemoButton} from "./demo-button";
import {colourCode, readSteps} from "./read-text";

const SAMPLES = {
    JavaScript: `// Says hello to everyone\nconst names = ["Ada", "Grace"];\n\nfor (const name of names) {\n  console.log("Hello, " + name + ", it is good to see you again");\n}`,
    Python: `# Says hello to everyone\nnames = ["Ada", "Grace"]\n\nfor name in names:\n    print("Hello, " + name + ", it is good to see you again")`,
    Rust: `// Says hello to everyone\nlet names = ["Ada", "Grace"];\n\nfor name in names {\n    println!("Hello, {name}, it is good to see you again");\n}`,
};

const COLOURS: Record<Piece["kind"], string | undefined> = {
    comment: "var(--tars-faint)",
    keyword: "var(--tint-purple)",
    number: "var(--tint-orange)",
    plain: undefined,
    text: "var(--tint-green)",
};

export function CodeDemo() {
    const [language, setLanguage] = useState<keyof typeof SAMPLES>("Rust");
    const [codes, setCodes] = useState(SAMPLES);
    const [wraps, setWraps] = useState(false);
    const [isCopied, setIsCopied] = useState(false);
    const code = codes[language];
    const space = wraps ? "whitespace-pre-wrap [overflow-wrap:anywhere]" : "whitespace-pre";

    const copy = async () => {
        // Without the clipboard there is nothing to tell but that it is not copied.
        await navigator.clipboard.writeText(code).then(
            () => setIsCopied(true),
            () => setIsCopied(false),
        );
    };

    return (
        <div className="tars-paper">
            <div className="rounded-(--tars-radius) bg-(--tars-fill) p-2">
                <div className="flex items-center gap-1 pb-2">
                    <Choices
                        label="Language"
                        options={["Rust", "Python", "JavaScript"]}
                        picked={language}
                        onPick={(next) => {
                            setLanguage(next);
                            setIsCopied(false);
                        }}
                    />
                    <span className="flex-1" />
                    <DemoButton aria-pressed={wraps} onClick={() => setWraps(!wraps)}>
                        Wrap
                    </DemoButton>
                    <DemoButton aria-label="Copy the code" onClick={copy}>
                        {isCopied ? <Check /> : <Copy />}
                    </DemoButton>
                </div>
                <div className="overflow-x-auto font-mono text-[13px] leading-5">
                    <div className={`relative grid min-w-full ${wraps ? "" : "w-max"}`}>
                        <pre
                            aria-hidden
                            className={`col-start-1 row-start-1 min-w-0 px-2 pb-2 ${space}`}
                        >
                            {colourCode(code).map(({kind, text}, index) => (
                                <span key={index} style={{color: COLOURS[kind]}}>
                                    {text}
                                </span>
                            ))}{" "}
                        </pre>
                        <textarea
                            aria-label="Code"
                            className={`col-start-1 row-start-1 min-w-0 resize-none overflow-hidden bg-transparent px-2 pb-2 text-transparent caret-(--tars-ink) outline-none ${space}`}
                            spellCheck={false}
                            value={code}
                            onChange={({target}) => {
                                setCodes({...codes, [language]: target.value});
                                setIsCopied(false);
                            }}
                        />
                    </div>
                </div>
            </div>
        </div>
    );
}

const FORMULAS: Record<string, {drawn: ReactNode; source: string}> = {
    Circle: {
        drawn: (
            <>
                <mi>A</mi>
                <mo>=</mo>
                <mi>π</mi>
                <msup>
                    <mi>r</mi>
                    <mn>2</mn>
                </msup>
            </>
        ),
        source: "A = \\pi r^2",
    },
    Roots: {
        drawn: (
            <>
                <mi>x</mi>
                <mo>=</mo>
                <mfrac>
                    <mrow>
                        <mo>−</mo>
                        <mi>b</mi>
                        <mo>±</mo>
                        <msqrt>
                            <msup>
                                <mi>b</mi>
                                <mn>2</mn>
                            </msup>
                            <mo>−</mo>
                            <mn>4</mn>
                            <mi>a</mi>
                            <mi>c</mi>
                        </msqrt>
                    </mrow>
                    <mrow>
                        <mn>2</mn>
                        <mi>a</mi>
                    </mrow>
                </mfrac>
            </>
        ),
        source: "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}",
    },
    Sum: {
        drawn: (
            <>
                <munderover>
                    <mo>∑</mo>
                    <mrow>
                        <mi>k</mi>
                        <mo>=</mo>
                        <mn>1</mn>
                    </mrow>
                    <mi>n</mi>
                </munderover>
                <mi>k</mi>
                <mo>=</mo>
                <mfrac>
                    <mrow>
                        <mi>n</mi>
                        <mo>(</mo>
                        <mi>n</mi>
                        <mo>+</mo>
                        <mn>1</mn>
                        <mo>)</mo>
                    </mrow>
                    <mn>2</mn>
                </mfrac>
            </>
        ),
        source: "\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}",
    },
};

export function EquationDemo() {
    const [picked, setPicked] = useState("Roots");
    const formula = FORMULAS[picked];

    return (
        <div className="tars-paper flex flex-col items-center gap-5">
            <Choices
                label="Formula"
                options={Object.keys(FORMULAS)}
                picked={picked}
                onPick={setPicked}
            />
            <div className="flex min-h-20 items-center text-[22px]">
                <math display="block">{formula?.drawn}</math>
            </div>
            <code className="rounded-md bg-(--tars-fill) px-3 py-1.5 text-center font-mono text-[13px] wrap-anywhere">
                {formula?.source}
            </code>
        </div>
    );
}

const SOURCE = `graph LR
  A[Idea] --> B[Draft]
  B --> C[Review]`;

export function MermaidDemo() {
    const [source, setSource] = useState(SOURCE);
    const [last, setLast] = useState(() => readSteps(SOURCE) ?? []);
    const steps = readSteps(source);

    return (
        <div className="tars-paper flex flex-col gap-4">
            <textarea
                aria-label="Source of the diagram"
                className="w-full resize-none rounded-(--tars-radius) bg-(--tars-fill) p-3 font-mono text-[13px] leading-5 text-(--tars-ink) outline-none focus:ring-2 focus:ring-(--tars-mark)"
                rows={4}
                spellCheck={false}
                value={source}
                onChange={({target}) => {
                    setSource(target.value);
                    setLast(readSteps(target.value) ?? last);
                }}
            />
            <div
                aria-label={`Diagram: ${(steps ?? last).join(", then ")}`}
                className={`flex min-h-16 flex-wrap items-center justify-center gap-y-2 text-sm ${steps ? "" : "opacity-40"}`}
                role="img"
            >
                {(steps ?? last).map((step, index) => (
                    <div key={index} className="flex items-center">
                        {index > 0 ? (
                            <svg
                                className="w-9"
                                fill="none"
                                stroke="currentColor"
                                viewBox="0 0 36 10"
                            >
                                <path d="M2 5h30m-5-4 5 4-5 4" />
                            </svg>
                        ) : null}
                        <span className="rounded-md border border-(--tars-ink) bg-(--tars-popover) px-3 py-1.5">
                            {step}
                        </span>
                    </div>
                ))}
            </div>
            <p className="min-h-5 text-center text-xs text-(--tars-faint)" role="status">
                {steps
                    ? null
                    : "This example only draws one line of steps. Tars draws whole Mermaid diagrams."}
            </p>
        </div>
    );
}
