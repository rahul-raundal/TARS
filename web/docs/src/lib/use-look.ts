"use client";

import type {Look} from "./looks";

import {useSyncExternalStore} from "react";

import {LOOK_KEY, isLook} from "./looks";

function subscribe(changed: () => void) {
    const observer = new MutationObserver(changed);

    observer.observe(document.documentElement, {attributeFilter: ["data-look"]});

    return () => observer.disconnect();
}

function current(): Look {
    const {look} = document.documentElement.dataset;

    return isLook(look) ? look : "classic";
}

function setLook(look: Look) {
    document.documentElement.dataset.look = look;
    try {
        localStorage.setItem(LOOK_KEY, look);
    } catch {
        // Without storage, the look lasts until the page is closed.
    }
}

/** The look of the site. It is an attribute of `<html>`, so CSS does the rest. */
export function useLook() {
    return [useSyncExternalStore(subscribe, current, () => "classic" as const), setLook] as const;
}
