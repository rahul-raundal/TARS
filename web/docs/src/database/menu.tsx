"use client";

import type {ReactNode} from "react";

import {Menu, MenuItem, MenuTrigger, Popover} from "react-aria-components";

export interface Command {
    readonly label: string;
    readonly run: () => void;
    readonly isOn?: boolean;
}

interface CommandMenuProps {
    /** The button that opens it, from `react-aria-components`. */
    children: ReactNode;
    commands: readonly Command[];
    /** For a menu that something else opens too, such as the right mouse button. */
    isOpen?: boolean;
    label: string;
    onOpenChange?: (isOpen: boolean) => void;
}

/** A menu in the colours of the look. */
export function CommandMenu({children, commands, label, ...trigger}: CommandMenuProps) {
    return (
        <MenuTrigger {...trigger}>
            {children}
            <Popover className="db-box" offset={4} placement="bottom start">
                <Menu
                    aria-label={label}
                    className="max-h-64 overflow-y-auto outline-none"
                    onAction={(key) => commands.find(({label}) => label === key)?.run()}
                >
                    {commands.map(({isOn, label}) => (
                        <MenuItem
                            key={label}
                            className="flex cursor-pointer items-center justify-between gap-4 rounded-(--tars-radius) px-2 py-1 outline-none data-focused:bg-(--tars-hover)"
                            id={label}
                            textValue={label}
                        >
                            {label}
                            {isOn ? <span aria-label="Chosen">✓</span> : null}
                        </MenuItem>
                    ))}
                </Menu>
            </Popover>
        </MenuTrigger>
    );
}

interface PickProps<Name extends string> {
    label: string;
    names: readonly (Name | {readonly id: Name; readonly name: string})[];
    onPick: (name: Name) => void;
    picked: Name;
}

/** One of several names, in a list that opens. */
export function Pick<Name extends string>({label, names, onPick, picked}: PickProps<Name>) {
    return (
        <select
            aria-label={label}
            className="db-field w-auto cursor-pointer"
            value={picked}
            onChange={({target}) => {
                const ids = names.map((name) => (typeof name === "string" ? name : name.id));
                const id = ids.find((id) => id === target.value);

                if (id !== undefined) onPick(id);
            }}
        >
            {names.map((name) => {
                const {id, name: text} = typeof name === "string" ? {id: name, name} : name;

                return (
                    <option key={id} value={id}>
                        {text}
                    </option>
                );
            })}
        </select>
    );
}
