"use client";

import type {Property, Rows} from "@/database/model";

import {useState} from "react";

import {Peek} from "@/database/row-page";
import {TRIP, TRIP_PROPERTIES} from "@/database/sample";
import {useDatabase} from "@/database/use-database";

interface Trip {
    /** Opens pages over the rows, as the app does in a gallery and a calendar. */
    isCentred?: boolean;
    properties?: readonly Property[];
    rows?: Rows;
}

/** The trip to Lisbon, with the page of a row that can be opened beside it. */
export function useTrip({isCentred = false, properties = TRIP_PROPERTIES, rows = TRIP}: Trip = {}) {
    const database = useDatabase({properties, rows});
    const [openId, setOpenId] = useState<string>();
    const row = database.rows.find(({id}) => id === openId);
    const peek = row && (
        <Peek
            isCentred={isCentred}
            properties={database.properties}
            row={row}
            set={database.set}
            onClose={() => setOpenId(undefined)}
        />
    );

    return {...database, open: ({id}: {id: string}) => setOpenId(id), peek};
}
