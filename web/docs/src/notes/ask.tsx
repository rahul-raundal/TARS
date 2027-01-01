"use client";

import {useEffect, useRef} from "react";

import {DemoButton} from "@/demos/demo-button";

interface AskProps {
    /** What happens after a yes, as on its button. */
    action: string;
    onClose: () => void;
    onYes: () => void;
    text: string;
    title: string;
}

/** A question before something that can't be taken back. */
export function Ask({action, onClose, onYes, text, title}: AskProps) {
    const cancel = useRef<HTMLButtonElement>(null);

    useEffect(() => cancel.current?.focus(), []);

    return (
        <div
            aria-label={title}
            className="db-box mx-auto my-3 flex max-w-sm flex-col gap-1 p-3!"
            role="alertdialog"
            onKeyDown={(event) => {
                if (event.key === "Escape") onClose();
            }}
        >
            <p className="font-semibold">{title}</p>
            <p className="text-(--tars-faint)">{text}</p>
            <div className="flex justify-end gap-1 pt-1">
                <DemoButton ref={cancel} onClick={onClose}>
                    Cancel
                </DemoButton>
                <DemoButton
                    className="bg-(--tars-button) text-(--tars-on-button) hover:bg-(--tars-button) hover:opacity-85"
                    onClick={() => {
                        onYes();
                        onClose();
                    }}
                >
                    {action}
                </DemoButton>
            </div>
        </div>
    );
}
