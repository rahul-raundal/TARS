"use client";

import type {Row, Rows} from "@/database/model";

import {DatabaseFrame} from "@/database/frame";
import {moveRow, newRow} from "@/database/model";
import {properties as pick} from "@/database/sample";
import {TableView} from "@/database/table-view";

import {useTrip} from "./use-trip";

const PROPERTIES = pick("name", "status", "date", "price", "paid");

/** The rows with a new one beside a row. */
const beside = (rows: Rows, id: string, added: Row, after: boolean) =>
    rows.flatMap((row) => (row.id !== id ? [row] : after ? [row, added] : [added, row]));

export function TableViewDemo() {
    const {change, onKeyDown, open, peek, properties, rows, set} = useTrip({
        properties: PROPERTIES,
    });

    return (
        <DatabaseFrame title="Lisbon in May" onKeyDown={onKeyDown}>
            <TableView
                commandsOf={(row) => [
                    {
                        label: "Insert above",
                        run: () => change(beside(rows, row.id, newRow(), false)),
                    },
                    {
                        label: "Insert below",
                        run: () => change(beside(rows, row.id, newRow(), true)),
                    },
                    {
                        label: "Duplicate",
                        run: () => change(beside(rows, row.id, newRow(row.cells), true)),
                    },
                    {label: "Delete", run: () => change(rows.filter((other) => other !== row))},
                ]}
                label="Lisbon in May"
                properties={properties}
                rows={rows}
                set={set}
                onAdd={() => change([...rows, newRow()])}
                onMove={(from, to) => change(moveRow(rows, from, to))}
                onOpen={open}
            />
            {peek}
        </DatabaseFrame>
    );
}
