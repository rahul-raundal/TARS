import type {ReactNode} from "react";

import defaults from "fumadocs-ui/mdx";

import {Keys} from "./keys";

interface AddBlockProps {
    /** Its name in the `/` menu. */
    menu: string;
    press?: string;
    /** What to type at the start of a line. */
    type?: string;
}

/** The ways to add a block. */
export function AddBlock({menu, press, type}: AddBlockProps) {
    const ways: [string, ReactNode][] = [
        [
            "Menu",
            <>
                Type <code>/</code> and pick <strong>{menu}</strong>
            </>,
        ],
    ];

    if (type !== undefined) {
        ways.push([
            "Typing",
            <>
                <code>{type.trimEnd()}</code>
                {type.endsWith(" ") ? " and a space" : null}, at the start of a line
            </>,
        ]);
    }
    if (press !== undefined) ways.push(["Keys", <Keys key="keys" press={press} />]);

    return (
        <defaults.table>
            <tbody>
                {ways.map(([name, how]) => (
                    <tr key={name}>
                        <th className="w-28 text-start" scope="row">
                            {name}
                        </th>
                        <td>{how}</td>
                    </tr>
                ))}
            </tbody>
        </defaults.table>
    );
}
