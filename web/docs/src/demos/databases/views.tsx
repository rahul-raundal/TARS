"use client";

import type {ChartPart, Measure} from "@/database/chart";
import type {ChartKind} from "@/database/chart-view";
import type {Scale} from "@/database/timeline-view";
import type {ViewName} from "@/database/views";

import {Xmark} from "@gravity-ui/icons";
import {useState} from "react";

import {BoardView} from "@/database/board-view";
import {CalendarView, SPANS} from "@/database/calendar-view";
import {MEASURES, chartParts} from "@/database/chart";
import {CHART_KINDS, ChartView} from "@/database/chart-view";
import {DatabaseFrame} from "@/database/frame";
import {CARD_SIZES, GalleryView, ListView, PREVIEWS} from "@/database/list-view";
import {Pick} from "@/database/menu";
import {moveRow, newRow, setCell, titleOf} from "@/database/model";
import {groupRows, valueInGroup} from "@/database/rules";
import {DATE, KIND, STATUS, TRIP, TRIP_PROPERTIES, properties as pick} from "@/database/sample";
import {TableView} from "@/database/table-view";
import {SCALE_NAMES, TimelineView} from "@/database/timeline-view";
import {DemoButton} from "@/demos/demo-button";

import {useTrip} from "./use-trip";

const BODIES: Record<string, string> = {
    boat: "Leaves at 10:30 from the small pier. Bring a jacket, as it is windy on the water.",
    dinner: "A table outside for four, at 20:00. Ask for the fish of the day.",
    hotel: "Breakfast until 11. The key is in the box beside the door.",
    tarts: "Warm ones with cinnamon. The queue is shorter after four.",
    train: "Platform 4, at 21:50. The cabin is in carriage 12.",
    tram: "Get on at the first stop, early in the morning, to find a seat.",
};

const ROWS = TRIP.map((row) => setCell(row, "body", BODIES[row.id]));

const named = (...ids: string[]) => pick(...ids).map(({id}) => id);
const ON_CARDS = named("kind", "date");

/** What every view can do with the rows of the trip. */
function useViews(isCentred = false) {
    const trip = useTrip({isCentred, rows: ROWS});
    const {change, open, properties, rows, set} = trip;
    const shown = (ids: readonly string[]) => properties.filter(({id}) => ids.includes(id));
    /** Adds a row and opens it, as it has no name yet. */
    const add = (cells?: Parameters<typeof newRow>[0]) => {
        const row = newRow(cells);

        change([...rows, row]);
        open(row);
    };
    const status = properties.find(({id}) => id === "status") ?? STATUS;

    return {
        ...trip,
        add,
        board: (hasColours: boolean) => (
            <BoardView
                groups={groupRows(rows, status).filter(({key, rows}) => key !== "" || rows.length)}
                hasColours={hasColours}
                properties={shown(ON_CARDS)}
                onAdd={({key}) => add({status: valueInGroup(status, key)})}
                onMove={(row, _, to) => set([row], "status", valueInGroup(status, to))}
                onOpen={open}
            />
        ),
        calendar: (span: (typeof SPANS)[number], hasWeekends: boolean) => (
            <CalendarView
                hasWeekends={hasWeekends}
                rows={rows}
                span={span}
                start="2027-05-03"
                onAdd={(day) => add({date: {start: day}})}
                onMove={(row, dates) => set([row], "date", dates)}
                onOpen={open}
            />
        ),
        shown,
        table: (ids: readonly string[]) => (
            <TableView
                label="Lisbon in May"
                properties={shown(ids)}
                rows={rows}
                set={set}
                onAdd={() => change([...rows, newRow()])}
                onMove={(from, to) => change(moveRow(rows, from, to))}
                onOpen={open}
            />
        ),
    };
}

const TABS = ["Table", "Board", "Gallery", "Calendar"] as const satisfies ViewName[];

/** One database in several views. */
export function DatabaseDemo() {
    const [view, setView] = useState<(typeof TABS)[number]>("Table");
    const {add, board, calendar, onKeyDown, open, peek, rows, shown, table} = useViews(
        view === "Gallery" || view === "Calendar",
    );

    return (
        <DatabaseFrame
            title="Lisbon in May"
            view={view}
            views={TABS}
            onKeyDown={onKeyDown}
            onView={setView}
        >
            {view === "Table" ? table(["name", "status", "kind", "date"]) : null}
            {view === "Board" ? board(true) : null}
            {view === "Calendar" ? calendar("Month", true) : null}
            {view === "Gallery" ? (
                <GalleryView
                    preview="Page cover"
                    properties={shown(["status"])}
                    rows={rows}
                    size="Medium"
                    onAdd={() => add()}
                    onOpen={open}
                />
            ) : null}
            {peek}
        </DatabaseFrame>
    );
}

interface SwitchProps {
    isOn: boolean;
    label: string;
    onSwitch: (isOn: boolean) => void;
}

export function Switch({isOn, label, onSwitch}: SwitchProps) {
    return (
        <label className="flex h-7 cursor-pointer items-center gap-1.5 px-1 text-[13px]">
            <input
                checked={isOn}
                className="ed-tick"
                type="checkbox"
                onChange={({target}) => onSwitch(target.checked)}
            />
            {label}
        </label>
    );
}

export function BoardDemo() {
    const {board, onKeyDown, peek} = useViews();
    const [hasColours, setHasColours] = useState(true);

    return (
        <DatabaseFrame
            tools={<Switch isOn={hasColours} label="Colour columns" onSwitch={setHasColours} />}
            onKeyDown={onKeyDown}
        >
            {board(hasColours)}
            {peek}
        </DatabaseFrame>
    );
}

export function ListDemo() {
    const {add, onKeyDown, open, peek, rows, shown} = useViews();

    return (
        <DatabaseFrame title="Lisbon in May" onKeyDown={onKeyDown}>
            <ListView
                properties={shown(["kind", "price"])}
                rows={rows}
                onAdd={() => add()}
                onOpen={open}
            />
            {peek}
        </DatabaseFrame>
    );
}

export function GalleryDemo() {
    const {add, onKeyDown, open, peek, rows, shown} = useViews(true);
    const [size, setSize] = useState<(typeof CARD_SIZES)[number]>("Medium");
    const [preview, setPreview] = useState<(typeof PREVIEWS)[number]>("Page content");

    return (
        <DatabaseFrame
            tools={
                <>
                    <Pick
                        label="Card preview"
                        names={PREVIEWS}
                        picked={preview}
                        onPick={setPreview}
                    />
                    <Pick label="Card size" names={CARD_SIZES} picked={size} onPick={setSize} />
                </>
            }
            onKeyDown={onKeyDown}
        >
            <GalleryView
                preview={preview}
                properties={shown(["status"])}
                rows={rows}
                size={size}
                onAdd={() => add()}
                onOpen={open}
            />
            {peek}
        </DatabaseFrame>
    );
}

export function CalendarDemo() {
    const {calendar, onKeyDown, peek} = useViews(true);
    const [span, setSpan] = useState<(typeof SPANS)[number]>("Month");
    const [hasWeekends, setHasWeekends] = useState(true);

    return (
        <DatabaseFrame
            tools={
                <>
                    <Switch isOn={hasWeekends} label="Show weekends" onSwitch={setHasWeekends} />
                    <Pick label="Show as" names={SPANS} picked={span} onPick={setSpan} />
                </>
            }
            onKeyDown={onKeyDown}
        >
            {calendar(span, hasWeekends)}
            {peek}
        </DatabaseFrame>
    );
}

export function TimelineDemo() {
    const {onKeyDown, open, peek, rows, set} = useViews();
    const [scale, setScale] = useState<Scale>("2 weeks");

    return (
        <DatabaseFrame
            tools={<Pick label="Scale" names={SCALE_NAMES} picked={scale} onPick={setScale} />}
            onKeyDown={onKeyDown}
        >
            <TimelineView
                from="2027-04-26"
                rows={rows}
                scale={scale}
                onDates={(row, dates) => set([row], "date", dates)}
                onOpen={open}
            />
            {peek}
        </DatabaseFrame>
    );
}

const FOR_EACH = [STATUS, KIND, DATE];

export function ChartDemo() {
    const {onKeyDown, open, peek, rows} = useViews();
    const [kind, setKind] = useState<ChartKind>("Vertical bars");
    const [forEach, setForEach] = useState("kind");
    const [by, setBy] = useState<Measure>("Sum of Price");
    const [picked, setPicked] = useState<string>();
    const property = TRIP_PROPERTIES.find(({id}) => id === forEach) ?? KIND;
    const parts = chartParts(rows, property, by);
    const part = parts.find(({key}) => key === picked);
    const show = ({key}: ChartPart) => setPicked(key);

    return (
        <DatabaseFrame
            tools={
                <>
                    <Pick
                        label="Kind of chart"
                        names={CHART_KINDS}
                        picked={kind}
                        onPick={setKind}
                    />
                    <Pick
                        label="For each"
                        names={FOR_EACH}
                        picked={forEach}
                        onPick={(id) => {
                            setForEach(id);
                            setPicked(undefined);
                        }}
                    />
                    <Pick label="Value" names={MEASURES} picked={by} onPick={setBy} />
                </>
            }
            onKeyDown={onKeyDown}
        >
            <ChartView by={by} kind={kind} parts={parts} onPick={show} />
            {part ? (
                <section
                    aria-label={part.name}
                    className="mt-2 rounded-(--tars-radius) border border-(--tars-line)"
                >
                    <div className="flex items-center gap-2 border-b border-(--tars-line) ps-2.5">
                        <span className="font-semibold">{part.name}</span>
                        <span className="flex-1 text-(--tars-faint)">{part.rows.length}</span>
                        <DemoButton
                            aria-label="Close the rows"
                            onClick={() => setPicked(undefined)}
                        >
                            <Xmark />
                        </DemoButton>
                    </div>
                    {part.rows.map((row) => (
                        <button
                            key={row.id}
                            className="block w-full cursor-pointer px-2.5 py-1.5 text-start hover:bg-(--tars-hover)"
                            type="button"
                            onClick={() => open(row)}
                        >
                            {titleOf(row)}
                        </button>
                    ))}
                </section>
            ) : null}
            {peek}
        </DatabaseFrame>
    );
}
