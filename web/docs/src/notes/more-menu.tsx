"use client";

import type {Command} from "@/database/menu";

import {Ellipsis} from "@gravity-ui/icons";
import {useState} from "react";
import {Button} from "react-aria-components";

import {CommandMenu} from "@/database/menu";

/**
 * The menu of a row. Tars opens it with the right mouse button. The dots are for the
 * examples, where there may be a finger or a keyboard instead.
 */
export function useMoreMenu(label: string, commands: readonly Command[]) {
    const [isOpen, setIsOpen] = useState(false);

    return {
        menu: (
            <CommandMenu commands={commands} isOpen={isOpen} label={label} onOpenChange={setIsOpen}>
                <Button
                    aria-label={label}
                    className="grid size-6 shrink-0 cursor-pointer place-content-center rounded text-(--tars-faint) hover:bg-(--tars-fill) data-pressed:bg-(--tars-fill) [&_svg]:size-3.5"
                >
                    <Ellipsis />
                </Button>
            </CommandMenu>
        ),
        openMenu: (event: {preventDefault: () => void}) => {
            event.preventDefault();
            setIsOpen(true);
        },
    };
}
