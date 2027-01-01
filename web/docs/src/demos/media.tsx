"use client";

import type {PointerEvent} from "react";

import {FileText, Paperclip, Pause, PlayFill, Volume, VolumeXmark} from "@gravity-ui/icons";
import {useRef, useState} from "react";

import {Choices, DemoButton} from "./demo-button";
import {Landscape} from "./landscape";

const SHAPES = {Circle: "50%", Rectangle: "0", Rounded: "16px"} as const;
const PLACES = {Centre: "center", Left: "flex-start", Right: "flex-end"} as const;

export function ImageDemo() {
    const [shape, setShape] = useState<keyof typeof SHAPES>("Rounded");
    const [place, setPlace] = useState<keyof typeof PLACES>("Centre");
    const [width, setWidth] = useState(70);

    return (
        <div className="tars-paper flex flex-col gap-4 text-[13px]">
            <div className="flex h-52 items-center" style={{justifyContent: PLACES[place]}}>
                <div
                    className="overflow-hidden transition-[border-radius]"
                    style={{
                        aspectRatio: shape === "Circle" ? "1" : "16 / 10",
                        borderRadius: SHAPES[shape],
                        maxHeight: "100%",
                        width: `${shape === "Circle" ? width * 0.6 : width}%`,
                    }}
                >
                    <Landscape className="size-full" />
                </div>
            </div>
            <div className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-1">
                <span className="text-(--tars-faint)">Shape</span>
                <Choices
                    label="Shape"
                    options={["Rectangle", "Rounded", "Circle"]}
                    picked={shape}
                    onPick={setShape}
                />
                <span className="text-(--tars-faint)">Position</span>
                <Choices
                    label="Position"
                    options={["Left", "Centre", "Right"]}
                    picked={place}
                    onPick={setPlace}
                />
                <label className="text-(--tars-faint)" htmlFor="image-width">
                    Width
                </label>
                <input
                    className="max-w-44 accent-(--tars-mark)"
                    id="image-width"
                    max={80}
                    min={25}
                    type="range"
                    value={width}
                    onChange={({target}) => setWidth(target.valueAsNumber)}
                />
            </div>
        </div>
    );
}

const SPEEDS = [1, 1.25, 1.5, 2, 0.5];

const clock = (seconds: number) =>
    `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;

export function SoundDemo() {
    const audio = useRef<HTMLAudioElement>(null);
    const [isPlaying, setIsPlaying] = useState(false);
    const [isMuted, setIsMuted] = useState(false);
    const [time, setTime] = useState(0);
    const [length, setLength] = useState(0);
    const [speed, setSpeed] = useState(0);

    const toggle = async () => {
        if (isPlaying) audio.current?.pause();
        // The browser refuses if it has no way to play. The button then stays as it is.
        else await audio.current?.play().catch(() => setIsPlaying(false));
    };

    const nextSpeed = () => {
        const next = (speed + 1) % SPEEDS.length;

        setSpeed(next);
        if (audio.current) audio.current.playbackRate = SPEEDS[next] ?? 1;
    };

    return (
        <div className="tars-paper text-sm">
            <audio
                ref={audio}
                muted={isMuted}
                preload="metadata"
                src="/chime.wav"
                onDurationChange={({currentTarget}) => setLength(currentTarget.duration)}
                onEnded={() => setIsPlaying(false)}
                onPause={() => setIsPlaying(false)}
                onPlay={() => setIsPlaying(true)}
                onTimeUpdate={({currentTarget}) => setTime(currentTarget.currentTime)}
            />
            <p className="pb-1 font-medium">Chime.wav</p>
            <div className="flex items-center gap-2 rounded-(--tars-radius) bg-(--tars-fill) p-1.5">
                <DemoButton aria-label={isPlaying ? "Pause" : "Play"} onClick={toggle}>
                    {isPlaying ? <Pause /> : <PlayFill />}
                </DemoButton>
                <input
                    aria-label="Time"
                    className="h-1 min-w-0 flex-1 accent-(--tars-mark)"
                    max={length || 1}
                    min={0}
                    step={0.1}
                    type="range"
                    value={time}
                    onChange={({target}) => {
                        if (audio.current) audio.current.currentTime = target.valueAsNumber;
                        setTime(target.valueAsNumber);
                    }}
                />
                <span className="text-xs tabular-nums">
                    {clock(time)} / {clock(length)}
                </span>
                <DemoButton
                    aria-label={isMuted ? "Turn the sound on" : "Turn the sound off"}
                    onClick={() => setIsMuted(!isMuted)}
                >
                    {isMuted ? <VolumeXmark /> : <Volume />}
                </DemoButton>
                <DemoButton aria-label="Speed" className="w-12 tabular-nums" onClick={nextSpeed}>
                    {SPEEDS[speed]}×
                </DemoButton>
            </div>
        </div>
    );
}

function sizeOf(bytes: number) {
    if (bytes < 1024) return `${bytes} bytes`;

    return bytes < 1024 * 1024
        ? `${Math.round(bytes / 1024)} KB`
        : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function FileDemo() {
    const [file, setFile] = useState<File>();

    return (
        <div className="tars-paper text-sm">
            <label className="flex cursor-pointer items-center gap-2.5 rounded-(--tars-radius) bg-(--tars-fill) px-3 py-2.5 focus-within:ring-2 focus-within:ring-(--tars-mark) hover:bg-(--tars-hover)">
                {file ? <FileText className="size-4" /> : <Paperclip className="size-4" />}
                <span className="min-w-0 truncate font-medium">{file?.name ?? "Add a file"}</span>
                {file ? (
                    <span className="shrink-0 text-(--tars-faint)">{sizeOf(file.size)}</span>
                ) : null}
                <input
                    className="sr-only"
                    type="file"
                    onChange={({target}) => setFile(target.files?.[0])}
                />
            </label>
            <p className="pt-2 text-xs text-(--tars-faint)">
                The file you choose here stays on your computer.
            </p>
        </div>
    );
}

const CARD =
    "flex overflow-hidden rounded-(--tars-radius) border border-(--tars-line) text-start text-sm";
const FORMS = ["Web address", "Mention", "Bookmark", "Embed"] as const;

export function WebDemo() {
    const [form, setForm] = useState<(typeof FORMS)[number]>("Bookmark");

    return (
        <div className="tars-paper flex flex-col gap-5">
            <Choices label="Paste as" options={FORMS} picked={form} onPick={setForm} />
            <div className="flex min-h-32 items-center">
                {form === "Web address" ? (
                    <p>
                        Read{" "}
                        <span className="underline underline-offset-4">
                            https://example.com/harbour
                        </span>{" "}
                        first.
                    </p>
                ) : form === "Mention" ? (
                    <p>
                        Read <span aria-hidden>🌊</span>{" "}
                        <span className="font-medium underline underline-offset-4">
                            A walk by the harbour
                        </span>{" "}
                        first.
                    </p>
                ) : form === "Bookmark" ? (
                    <div className={`${CARD} w-full`}>
                        <div className="min-w-0 flex-1 p-3">
                            <p className="truncate font-medium">A walk by the harbour</p>
                            <p className="line-clamp-2 text-xs text-(--tars-faint)">
                                Two hours along the water, with a stop at the old market.
                            </p>
                            <p className="pt-2 text-xs">🌊 example.com</p>
                        </div>
                        <Landscape className="w-28 shrink-0" />
                    </div>
                ) : (
                    <div className={`${CARD} w-full flex-col`}>
                        <p className="border-b border-(--tars-line) px-3 py-1.5 text-xs">
                            example.com
                        </p>
                        <div className="p-4">
                            <p className="tars-heading text-lg">A walk by the harbour</p>
                            <p className="text-xs text-(--tars-faint)">
                                The page itself, inside your note.
                            </p>
                        </div>
                    </div>
                )}
            </div>
        </div>
    );
}

const START_LINE = "60,120 92,78 126,112 160,60 204,118 240,84 280,120";

export function DrawingDemo() {
    const [lines, setLines] = useState<readonly string[]>([START_LINE]);

    const place = (event: PointerEvent<SVGSVGElement>) => {
        const box = event.currentTarget.getBoundingClientRect();
        const x = ((event.clientX - box.left) / box.width) * 340;
        const y = ((event.clientY - box.top) / box.height) * 180;

        return `${x.toFixed(1)},${y.toFixed(1)}`;
    };

    return (
        <div className="tars-paper flex flex-col gap-2">
            <svg
                aria-label="Example of a drawing. Draw in it with the mouse, a pen or a finger."
                className="w-full cursor-crosshair touch-none rounded-(--tars-radius) border border-(--tars-line) bg-(--tars-popover)"
                fill="none"
                role="img"
                stroke="var(--tars-ink)"
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth="2.5"
                viewBox="0 0 340 180"
                onPointerDown={(event) => {
                    event.currentTarget.setPointerCapture(event.pointerId);
                    const point = place(event);

                    // A point of its own can't be seen.
                    setLines([...lines, `${point} ${point}`]);
                }}
                onPointerMove={(event) => {
                    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
                    const point = place(event);

                    setLines((lines) => [...lines.slice(0, -1), `${lines.at(-1) ?? ""} ${point}`]);
                }}
            >
                {lines.map((points, index) => (
                    <polyline key={index} points={points} />
                ))}
            </svg>
            <div className="flex gap-1">
                <DemoButton
                    disabled={lines.length === 0}
                    onClick={() => setLines(lines.slice(0, -1))}
                >
                    Undo
                </DemoButton>
                <DemoButton disabled={lines.length === 0} onClick={() => setLines([])}>
                    Clear
                </DemoButton>
            </div>
        </div>
    );
}
