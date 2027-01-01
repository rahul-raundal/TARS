"use client";

import type {Property, Rows, Value} from "@/database/model";

import {Check, ChevronDown, Plus} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {DatabaseFrame} from "@/database/frame";
import {CommandMenu, Pick} from "@/database/menu";
import {cleaned, newRow, optionsOf} from "@/database/model";
import {KIND, NAME, PAID, PRICE, STATUS, TRIP, properties as pick} from "@/database/sample";
import {TableView} from "@/database/table-view";
import {useDatabase} from "@/database/use-database";
import {DemoButton} from "@/demos/demo-button";

import {useTrip} from "./use-trip";
import {Switch} from "./views";

const FORM_BUTTON =
    "h-8 self-start bg-(--tars-button) px-3.5 font-medium text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85";

interface Question {
    readonly id: "kind" | "name" | "price" | "spicy";
    readonly isRequired: boolean;
    /** Only asked for these answers to the question about the kind. */
    readonly only?: readonly string[];
    readonly text: string;
}

const SPICY: Property = {id: "spicy", name: "Spicy is fine", type: "checkbox"};
const ASKED: Record<Question["id"], Property> = {
    kind: KIND,
    name: NAME,
    price: PRICE,
    spicy: SPICY,
};
const QUESTIONS: readonly Question[] = [
    {id: "name", isRequired: true, text: "What should we do?"},
    {id: "kind", isRequired: false, text: "What kind of thing is it?"},
    {id: "spicy", isRequired: false, only: ["Food"], text: "Is spicy food fine?"},
    {id: "price", isRequired: false, text: "What does it cost?"},
];

export function FormDemo() {
    const {change, onKeyDown, rows, set} = useDatabase({
        properties: [NAME, KIND, PRICE],
        rows: TRIP.slice(0, 2),
    });
    const [isEditing, setIsEditing] = useState(false);
    const [questions, setQuestions] = useState(QUESTIONS);
    const [answers, setAnswers] = useState<Readonly<Record<string, Value | undefined>>>({});
    const [wasTried, setWasTried] = useState(false);
    const [isSent, setIsSent] = useState(false);
    const asked = questions.filter(
        ({only}) => !only || only.includes(String(answers["kind"] ?? "")),
    );
    const answer = (id: string, value: Value | undefined) =>
        setAnswers({...answers, [id]: cleaned(value)});

    const send = () => {
        const isComplete = asked.every(
            ({id, isRequired}) => !isRequired || answers[id] !== undefined,
        );

        setWasTried(!isComplete);
        if (!isComplete) return;
        const cells = asked.map(({id}) => [id, answers[id]]);

        change([...rows, newRow(Object.fromEntries(cells))]);
        setAnswers({});
        setIsSent(true);
    };

    const changeQuestion = (id: string, change: Partial<Question>) =>
        setQuestions(questions.map((one) => (one.id === id ? {...one, ...change} : one)));

    const field = ({id, text}: Question) => {
        const value = answers[id];
        const property = ASKED[id];

        if (property.type === "checkbox") {
            return (
                <input
                    aria-label={text}
                    checked={value === true}
                    className="ed-tick"
                    type="checkbox"
                    onChange={({target}) => answer(id, target.checked)}
                />
            );
        }
        if (optionsOf(property).length > 0) {
            return (
                <Pick
                    label={text}
                    names={[
                        {id: "", name: "Choose…"},
                        ...optionsOf(property).map(({name}) => name),
                    ]}
                    picked={typeof value === "string" ? value : ""}
                    onPick={(name) => answer(id, name)}
                />
            );
        }

        return (
            <input
                aria-label={text}
                className="db-field"
                type={property.type === "number" ? "number" : "text"}
                value={typeof value === "number" || typeof value === "string" ? value : ""}
                onChange={({target}) =>
                    answer(
                        id,
                        property.type === "number" && target.value !== ""
                            ? Number(target.value)
                            : target.value,
                    )
                }
            />
        );
    };

    return (
        <DatabaseFrame
            tools={
                <>
                    <DemoButton aria-pressed={!isEditing} onClick={() => setIsEditing(false)}>
                        Fill in
                    </DemoButton>
                    <DemoButton aria-pressed={isEditing} onClick={() => setIsEditing(true)}>
                        Edit form
                    </DemoButton>
                </>
            }
            onKeyDown={onKeyDown}
        >
            <p className="tars-heading text-xl">Ideas for Lisbon</p>
            {isEditing ? (
                questions.map(({id, isRequired, only, text}) => (
                    <div
                        key={id}
                        className="flex flex-col gap-1 rounded-(--tars-radius) border border-(--tars-line) p-2"
                    >
                        <input
                            aria-label={`Question about ${ASKED[id].name}`}
                            className="db-field"
                            value={text}
                            onChange={({target}) => changeQuestion(id, {text: target.value})}
                        />
                        <div className="flex flex-wrap items-center justify-between gap-2 text-[13px]">
                            <Switch
                                isOn={isRequired}
                                label="Required"
                                onSwitch={(isRequired) => changeQuestion(id, {isRequired})}
                            />
                            {only ? (
                                <span className="text-(--tars-faint)">
                                    Ask this only for {only.join(", ")}
                                </span>
                            ) : null}
                        </div>
                    </div>
                ))
            ) : isSent ? (
                <div className="flex flex-col gap-2 py-4" role="status">
                    <p className="text-lg font-semibold">Thank you!</p>
                    <p>Your answer was added.</p>
                    <DemoButton
                        className="self-start border border-(--tars-line)"
                        onClick={() => setIsSent(false)}
                    >
                        Fill in again
                    </DemoButton>
                </div>
            ) : (
                <div className="flex flex-col gap-3.5">
                    {asked.map((question) => (
                        <div key={question.id} className="flex flex-col items-start gap-1.5">
                            <p className="font-medium">
                                {question.text}
                                {question.isRequired ? (
                                    <span className="text-(--tint-red)"> *</span>
                                ) : null}
                            </p>
                            {field(question)}
                            {wasTried &&
                            question.isRequired &&
                            answers[question.id] === undefined ? (
                                <p className="text-xs text-(--tint-red)" role="alert">
                                    Please answer this question
                                </p>
                            ) : null}
                        </div>
                    ))}
                    <DemoButton className={FORM_BUTTON} onClick={send}>
                        Submit
                    </DemoButton>
                </div>
            )}
            <div className="mt-3 border-t border-(--tars-line) pt-3">
                <p className="pb-1 text-xs text-(--tars-faint)">The same database as a table</p>
                <TableView
                    label="Ideas for Lisbon"
                    properties={[NAME, KIND, PRICE]}
                    rows={rows}
                    set={set}
                />
            </div>
        </DatabaseFrame>
    );
}

const TEMPLATES = [
    {
        cells: {
            body: "Opens at:\nTable for:\nWhat to try:",
            kind: "Food",
            name: "Restaurant",
            status: "Not started",
        },
        name: "Restaurant",
    },
    {
        cells: {
            body: "How to get there:\nTickets:\nBest time:",
            kind: "Sight",
            name: "Day trip",
            status: "Not started",
        },
        name: "Day trip",
    },
];

export function TemplatesDemo() {
    const {change, onKeyDown, open, peek, properties, rows, set} = useTrip({
        properties: pick("name", "status", "kind"),
        rows: TRIP.slice(0, 4),
    });
    const add = (cells?: Rows[number]["cells"]) => {
        const row = newRow(cells);

        change([...rows, row]);
        open(row);
    };

    return (
        <DatabaseFrame
            tools={
                <span className="flex">
                    <DemoButton
                        className="rounded-e-none bg-(--tars-button) text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85"
                        onClick={() => add()}
                    >
                        New
                    </DemoButton>
                    <CommandMenu
                        commands={[
                            ...TEMPLATES.map(({cells, name}) => ({
                                label: name,
                                run: () => add(cells),
                            })),
                            {label: "Empty page", run: () => add()},
                        ]}
                        label="New page from a template"
                    >
                        <Button
                            aria-label="Templates"
                            className="grid h-7 w-7 cursor-pointer place-content-center rounded-e-(--tars-radius) border-s border-(--tars-on-button)/30 bg-(--tars-button) text-(--tars-on-button) hover:opacity-85"
                        >
                            <ChevronDown className="size-3.5" />
                        </Button>
                    </CommandMenu>
                </span>
            }
            onKeyDown={onKeyDown}
        >
            <TableView
                label="Lisbon in May"
                properties={properties}
                rows={rows}
                set={set}
                onAdd={() => add()}
                onOpen={open}
            />
            {peek}
        </DatabaseFrame>
    );
}

const PRESS: Property = {id: "press", name: "Finish", type: "button"};

export function RowButtonDemo() {
    const {change, onKeyDown, rows, set} = useDatabase({
        properties: [NAME, STATUS, PAID, PRESS],
        rows: TRIP.slice(2),
    });
    const [added, setAdded] = useState(0);
    const isFull = added >= 3;

    return (
        <DatabaseFrame
            tools={
                <DemoButton
                    className="border border-(--tars-line) bg-(--tars-popover)"
                    disabled={isFull}
                    onClick={() => {
                        setAdded(added + 1);
                        change([...rows, newRow({name: "Buy tickets", status: "Not started"})]);
                    }}
                >
                    <Plus /> Add a booking
                </DemoButton>
            }
            onKeyDown={onKeyDown}
        >
            <TableView
                label="Lisbon in May"
                properties={[NAME, STATUS, PAID, PRESS]}
                renderButton={(row) => (
                    <DemoButton
                        className="h-6 border border-(--tars-line) bg-(--tars-popover)"
                        onClick={() =>
                            change(
                                rows.map((one) =>
                                    one.id === row.id
                                        ? {
                                              ...one,
                                              cells: {...one.cells, paid: true, status: "Done"},
                                          }
                                        : one,
                                ),
                            )
                        }
                    >
                        <Check /> Paid
                    </DemoButton>
                )}
                rows={rows}
                set={set}
            />
        </DatabaseFrame>
    );
}

export function AutomationDemo() {
    const {change, onKeyDown, properties, rows, set} = useDatabase({
        properties: pick("name", "status", "paid"),
        rows: TRIP.slice(2),
    });
    const [isOn, setIsOn] = useState(true);

    return (
        <DatabaseFrame onKeyDown={onKeyDown}>
            <div className="flex items-center gap-3 rounded-(--tars-radius) border border-(--tars-line) px-3 py-2">
                <input
                    aria-label="Done means paid"
                    checked={isOn}
                    className="ed-tick"
                    type="checkbox"
                    onChange={({target}) => setIsOn(target.checked)}
                />
                <div>
                    <p>Done means paid</p>
                    <p className="text-xs text-(--tars-faint)">
                        “Status” is edited, for pages where Status is Done → tick Paid
                    </p>
                </div>
            </div>
            <TableView
                label="Lisbon in May"
                properties={properties}
                rows={rows}
                set={(ids, property, value) => {
                    if (!isOn || property !== "status" || value !== "Done") {
                        return set(ids, property, value);
                    }
                    change(
                        rows.map((row) =>
                            ids.includes(row.id)
                                ? {...row, cells: {...row.cells, paid: true, status: value}}
                                : row,
                        ),
                    );
                }}
                onAdd={() => change([...rows, newRow()])}
            />
            {isOn ? null : (
                <p className="flex items-center gap-1 text-xs text-(--tars-faint)">
                    <Plus className="size-3 rotate-45" /> The automation is off
                </p>
            )}
        </DatabaseFrame>
    );
}
