"use client";

import {useSyncExternalStore} from "react";

const subscribe = () => () => {};

/** False while the page is made on the server and in the first render. */
export function useMounted() {
    return useSyncExternalStore(
        subscribe,
        () => true,
        () => false,
    );
}
