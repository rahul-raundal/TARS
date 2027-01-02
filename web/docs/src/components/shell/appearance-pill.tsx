"use client";

// Adapted from the HeroUI docs (Apache-2.0, see licenses/heroui.txt). Changed for Tars.

import type {Look} from "@/lib/looks";

import {ChevronDown, Display, Moon, Sun} from "@gravity-ui/icons";
import {Button, ListBox, Popover, Tooltip} from "@heroui/react";
import {useTheme} from "next-themes";
import {useState} from "react";

import {LookSwatch} from "@/components/look-swatch";
import {LOOKS, isLook} from "@/lib/looks";
import {useLook} from "@/lib/use-look";
import {useMounted} from "@/lib/use-mounted";
import {cn} from "@/utils/cn";

const MODES = ["dark", "light", "system"] as const;

type Mode = (typeof MODES)[number];

const MODE_ICONS = {dark: Moon, light: Sun, system: Display};
const MODE_LABELS: Record<Mode, string> = {
    dark: "Dark",
    light: "Light",
    system: "Like your computer",
};

/** One click goes from dark to light to what the computer uses. */
function ModeToggle() {
    const {setTheme, theme} = useTheme();
    const isMounted = useMounted();
    const mode = (isMounted && MODES.find((mode) => mode === theme)) || "system";
    const next = MODES[(MODES.indexOf(mode) + 1) % MODES.length] ?? "system";
    const Icon = MODE_ICONS[mode];

    return (
        <Tooltip delay={300}>
            <Button
                isIconOnly
                aria-label={`Colours: ${MODE_LABELS[mode]}. Change to: ${MODE_LABELS[next]}`}
                className="docs-pill-segment h-7 w-[30px] min-w-0"
                size="sm"
                variant="ghost"
                onPress={() => setTheme(next)}
            >
                <Icon className="size-3.5" />
            </Button>
            <Tooltip.Content placement="bottom">{MODE_LABELS[mode]}</Tooltip.Content>
        </Tooltip>
    );
}

function LookPicker() {
    const [look, setLook] = useLook();
    const [isOpen, setIsOpen] = useState(false);

    return (
        <Popover isOpen={isOpen} onOpenChange={setIsOpen}>
            <Button
                aria-label="Look of these pages"
                className="docs-pill-segment h-7 min-w-0 gap-1 px-2"
                data-open={isOpen}
                size="sm"
                variant="ghost"
            >
                <LookSwatch className="size-4" look={look} />
                <ChevronDown
                    className={cn(
                        "size-3 transition-transform duration-150",
                        isOpen && "rotate-180",
                    )}
                />
            </Button>
            <Popover.Content
                className="w-[340px] max-w-[calc(100vw-24px)] rounded-3xl bg-(--docs-popover)"
                offset={8}
                placement="bottom end"
            >
                <Popover.Dialog
                    aria-label="Look of these pages"
                    className="flex flex-col gap-4 px-4 py-5"
                >
                    <ListBox
                        disallowEmptySelection
                        aria-label="Look"
                        className="grid grid-cols-5 gap-x-0 gap-y-4 overflow-visible p-0"
                        // Otherwise Esc only tries to clear the choice, and the menu stays open.
                        escapeKeyBehavior="none"
                        items={LOOKS}
                        layout="grid"
                        selectedKeys={new Set<Look>([look])}
                        selectionMode="single"
                        onSelectionChange={(keys) => {
                            const [chosen] = keys === "all" ? [] : [...keys];

                            if (isLook(chosen)) setLook(chosen);
                        }}
                    >
                        {(item) => (
                            <ListBox.Item
                                className="group m-0 flex h-auto min-h-0 flex-col items-center gap-2 rounded-xl p-0 hover:bg-transparent data-[hovered=true]:bg-transparent data-[selected=true]:bg-transparent"
                                id={item.id}
                                textValue={item.name}
                            >
                                <LookSwatch
                                    className="size-10 group-data-[selected=true]:ring-2 group-data-[selected=true]:ring-accent group-data-[selected=true]:ring-offset-2 group-data-[selected=true]:ring-offset-(--docs-popover)"
                                    look={item.id}
                                />
                                <span className="text-center text-xs leading-4 font-medium text-(--docs-fg-muted) group-data-[selected=true]:text-foreground">
                                    {item.name}
                                </span>
                            </ListBox.Item>
                        )}
                    </ListBox>
                    <p className="text-xs leading-5 text-(--docs-fg-muted)">
                        Engraving is only for these pages. Tars has the other four.
                    </p>
                </Popover.Dialog>
            </Popover.Content>
        </Popover>
    );
}

/** Light or dark on the left, the look on the right. */
export function AppearancePill({className}: {className?: string}) {
    return (
        <div className={cn("docs-pill flex h-8 items-center gap-0.5 p-0.5", className)}>
            <ModeToggle />
            <span aria-hidden className="h-3 w-px shrink-0 bg-(--docs-divider)" />
            <LookPicker />
        </div>
    );
}
