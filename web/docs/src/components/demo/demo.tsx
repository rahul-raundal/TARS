import type {DemoName} from "@/demos";
import type {DemoInfo} from "@/demos/types";

import {DEMOS} from "@/demos";
import {cn} from "@/utils/cn";

import {DemoFrame} from "./demo-frame";
import {DemoKeys} from "./demo-keys";
import {DemoStage} from "./demo-stage";

/** An example to try, with the keys to press below it. */
export function Demo({name}: {name: DemoName}) {
    const {Component, keys, wide}: DemoInfo = DEMOS[name];

    return (
        <div className="demo not-prose my-6">
            <DemoFrame
                // The menu of an example goes over its keys and the next example.
                className={cn(
                    "relative z-1 focus-within:z-5",
                    keys.length > 0 && "rounded-b-none pb-0",
                )}
                stageClassName="min-h-[220px] overflow-visible"
            >
                <DemoStage wide={wide}>
                    <Component />
                </DemoStage>
            </DemoFrame>
            {keys.length > 0 ? <DemoKeys keys={keys} /> : null}
        </div>
    );
}
