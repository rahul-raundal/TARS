"use client";

import type {PointerEvent} from "react";

import type {Dot, Forces, Graph, Point} from "./graph";

import {ArrowsExpand} from "@gravity-ui/icons";
import {useEffect, useRef, useState} from "react";

import {DemoButton} from "@/demos/demo-button";
import {cn} from "@/utils/cn";

import {Simulation} from "./graph";

export interface Display {
    readonly dotSize: number;
    readonly hasArrows: boolean;
    readonly lineWidth: number;
    /** Higher keeps names readable from further away. */
    readonly textFade: number;
}

interface GraphViewProps {
    display: Display;
    forces: Forces;
    graph: Graph;
    label: string;
    /** The note in the middle, if the graph is around one. */
    middle?: string;
    onOpen: (dot: Dot) => void;
}

interface Camera {
    readonly x: number;
    readonly y: number;
    readonly zoom: number;
}

interface Hold {
    /** Empty while everything is moved. */
    readonly id: string | undefined;
    readonly isMoving: boolean;
    readonly last: Point;
}

const [WIDTH, HEIGHT] = [640, 400];
const START: Camera = {x: 0, y: 0, zoom: 1};
const CLOSEST_ZOOM = 4;
const WIDEST_ZOOM = 0.3;
/** How far the pointer moves before it is a drag and not a click. */
const SLACK = 4;
const PAN = 24;

const zoomBy = (camera: Camera, factor: number): Camera => ({
    ...camera,
    zoom: Math.min(CLOSEST_ZOOM, Math.max(WIDEST_ZOOM, camera.zoom * factor)),
});

/** The camera that has every dot in view. */
function cameraFor(positions: ReadonlyMap<string, Point>): Camera {
    const places = [...positions.values()];

    if (places.length === 0) return START;
    const [xs, ys] = [places.map(([x]) => x), places.map(([, y]) => y)];
    const [left, right] = [Math.min(...xs), Math.max(...xs)];
    const [top, bottom] = [Math.min(...ys), Math.max(...ys)];

    return {
        x: (left + right) / 2,
        y: (top + bottom) / 2,
        zoom: Math.min(1.4, WIDTH / (right - left + 120), HEIGHT / (bottom - top + 90)),
    };
}

interface Animation {
    current: Simulation;
    forces: Forces;
    /** What is asked from the browser next. 0 if nothing is. */
    frame: {current: number};
    held: {readonly current: {at: Point; id: string} | undefined};
    setPositions: (positions: ReadonlyMap<string, Point>) => void;
}

/** Moves the dots a little in every frame, until they rest. */
function animate(animation: Animation) {
    const {current, forces, frame, held, setPositions} = animation;

    current.step(forces, held.current);
    setPositions(current.positions);
    frame.current = current.isStill ? 0 : requestAnimationFrame(() => animate(animation));
}

/** The dots of a graph, which find their own places. */
export function GraphView({display, forces, graph, label, middle, onOpen}: GraphViewProps) {
    const svg = useRef<SVGSVGElement>(null);
    const simulation = useRef<Simulation | null>(null);
    const held = useRef<{at: Point; id: string} | undefined>(undefined);
    const frame = useRef(0);
    const isInView = useRef(false);
    const [positions, setPositions] = useState<ReadonlyMap<string, Point>>(new Map());
    const [camera, setCamera] = useState(START);
    const [pointed, setPointed] = useState<string>();
    const [hold, setHold] = useState<Hold>();

    useEffect(() => {
        const isCalm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        const isFirst = !isInView.current;
        const current = (simulation.current ??= new Simulation(graph));

        current.show(graph);
        // The first picture has found its places already, and nothing moves by itself.
        if (isFirst || isCalm) current.settle(forces);
        frame.current = requestAnimationFrame(() => {
            if (isFirst) setCamera(cameraFor(current.positions));
            isInView.current = true;
            animate({current, forces, frame, held, setPositions});
        });

        return () => cancelAnimationFrame(frame.current);
    }, [forces, graph]);

    // The wheel belongs to the page until the graph was clicked.
    useEffect(() => {
        const element = svg.current;
        const turn = (event: WheelEvent) => {
            if (document.activeElement !== element) return;
            event.preventDefault();
            setCamera((camera) => zoomBy(camera, Math.exp(-event.deltaY / 500)));
        };

        element?.addEventListener("wheel", turn, {passive: false});

        return () => element?.removeEventListener("wheel", turn);
    }, []);

    /** From the pointer to a place among the dots. */
    const placeOf = ({clientX, clientY}: PointerEvent): Point => {
        const box = svg.current?.getBoundingClientRect();

        if (!box) return [0, 0];
        const scale = Math.max(WIDTH / box.width, HEIGHT / box.height) / camera.zoom;

        return [
            camera.x + (clientX - box.left - box.width / 2) * scale,
            camera.y + (clientY - box.top - box.height / 2) * scale,
        ];
    };
    const wake = () => {
        const current = simulation.current;

        current?.warmUp(0.05);
        if (current && frame.current === 0) animate({current, forces, frame, held, setPositions});
    };
    const grab = (event: PointerEvent, id?: string) => {
        if (event.button !== 0) return;
        event.stopPropagation();
        svg.current?.setPointerCapture(event.pointerId);
        svg.current?.focus({preventScroll: true});
        setHold({id, isMoving: false, last: [event.clientX, event.clientY]});
    };
    const drag = (event: PointerEvent) => {
        if (!hold) return;
        const [dx, dy] = [event.clientX - hold.last[0], event.clientY - hold.last[1]];

        if (!hold.isMoving && Math.hypot(dx, dy) < SLACK) return;
        if (hold.id === undefined) {
            const scale = WIDTH / (svg.current?.getBoundingClientRect().width ?? WIDTH);

            setCamera({
                ...camera,
                x: camera.x - (dx * scale) / camera.zoom,
                y: camera.y - (dy * scale) / camera.zoom,
            });
        } else {
            held.current = {at: placeOf(event), id: hold.id};
            wake();
        }
        setHold({...hold, isMoving: true, last: [event.clientX, event.clientY]});
    };
    const drop = () => {
        const dot = graph.dots.find(({id}) => id === hold?.id);

        held.current = undefined;
        setHold(undefined);
        if (dot && hold && !hold.isMoving) onOpen(dot);
    };

    const main = hold?.id ?? pointed;
    const near = new Set(
        graph.lines.flatMap(({from, to}) => (from === main || to === main ? [from, to] : [])),
    );
    const isDimmed = (id: string) => main !== undefined && id !== main && !near.has(id);
    const radiusOf = ({incoming}: Dot) =>
        Math.max(
            2,
            Math.min(36, 4 * Math.sqrt(1 + incoming)) * display.dotSize * Math.sqrt(camera.zoom),
        );
    const nameOpacity = Math.min(1, Math.max(0, Math.log2(camera.zoom) + 1.2 + display.textFade));
    const at = (id: string): Point => {
        const [x, y] = positions.get(id) ?? [0, 0];

        return [(x - camera.x) * camera.zoom, (y - camera.y) * camera.zoom];
    };
    const moves: Record<string, () => void> = {
        "+": () => setCamera(zoomBy(camera, 1.25)),
        "-": () => setCamera(zoomBy(camera, 0.8)),
        "=": () => setCamera(zoomBy(camera, 1.25)),
    };

    return (
        <div className="relative">
            <svg
                ref={svg}
                aria-label={label}
                className={cn(
                    "block h-auto w-full touch-pan-y rounded-(--tars-radius) outline-none select-none focus-visible:outline-2 focus-visible:outline-(--tars-mark)",
                    hold?.isMoving && hold.id === undefined ? "cursor-grabbing" : "cursor-grab",
                )}
                role="group"
                tabIndex={0}
                viewBox={`${-WIDTH / 2} ${-HEIGHT / 2} ${WIDTH} ${HEIGHT}`}
                onKeyDown={(event) => {
                    if (event.ctrlKey || event.metaKey || event.altKey) return;
                    const step = (PAN * (event.shiftKey ? 4 : 1)) / camera.zoom;
                    const pan = {
                        ArrowDown: [0, step],
                        ArrowLeft: [-step, 0],
                        ArrowRight: [step, 0],
                        ArrowUp: [0, -step],
                    }[event.key];
                    const move = moves[event.key];

                    if (pan) {
                        const [dx = 0, dy = 0] = pan;

                        setCamera({...camera, x: camera.x + dx, y: camera.y + dy});
                    } else if (move) move();
                    else return;
                    event.preventDefault();
                }}
                onPointerCancel={drop}
                onPointerDown={grab}
                onPointerMove={drag}
                onPointerUp={drop}
            >
                {/* Something to drag where no dot is. */}
                <rect
                    fill="transparent"
                    height={HEIGHT}
                    width={WIDTH}
                    x={-WIDTH / 2}
                    y={-HEIGHT / 2}
                />
                {positions.size === 0
                    ? null
                    : graph.lines.map((line) => {
                          const {from, isBothWays, to} = line;
                          const isMain = from === main || to === main;

                          return (
                              <LineShape
                                  key={`${from} ${to}`}
                                  className={cn(
                                      isMain
                                          ? "stroke-(--tars-mark)"
                                          : "stroke-(--tars-faint) opacity-50",
                                      main !== undefined && !isMain && "opacity-15",
                                  )}
                                  ends={[at(from), at(to)]}
                                  hasArrow={display.hasArrows}
                                  isBothWays={isBothWays}
                                  radii={[from, to].map((id) => {
                                      const dot = graph.dots.find((dot) => dot.id === id);

                                      return dot ? radiusOf(dot) : 0;
                                  })}
                                  width={display.lineWidth}
                              />
                          );
                      })}
                {positions.size === 0
                    ? null
                    : graph.dots.map((dot) => {
                          const [x, y] = at(dot.id);
                          const radius = radiusOf(dot);
                          const isMain = dot.id === main;

                          return (
                              <g
                                  key={dot.id}
                                  className={cn(
                                      "cursor-pointer transition-opacity duration-150",
                                      isDimmed(dot.id) && "opacity-25",
                                  )}
                                  transform={`translate(${x.toFixed(2)} ${y.toFixed(2)})`}
                                  onPointerDown={(event) => grab(event, dot.id)}
                                  onPointerEnter={() => setPointed(dot.id)}
                                  onPointerLeave={() => setPointed(undefined)}
                              >
                                  {/* Larger than the dot, so that a finger finds it. */}
                                  <circle fill="transparent" r={Math.max(14, radius + 4)} />
                                  <circle
                                      className={cn(
                                          isMain || dot.id === middle
                                              ? "fill-(--tars-mark)"
                                              : dot.kind === "tag"
                                                ? "fill-(--tint-green)"
                                                : dot.kind === "file"
                                                  ? "fill-(--tint-orange)"
                                                  : "fill-(--tars-faint)",
                                      )}
                                      r={radius}
                                      style={
                                          dot.colour !== undefined && !isMain
                                              ? {fill: `var(--tint-${dot.colour})`}
                                              : undefined
                                      }
                                  />
                                  <text
                                      className="fill-(--tars-ink) text-[11px]"
                                      opacity={isMain || near.has(dot.id) ? 1 : nameOpacity}
                                      textAnchor="middle"
                                      y={radius + 13}
                                  >
                                      {dot.name}
                                  </text>
                              </g>
                          );
                      })}
            </svg>
            <DemoButton
                aria-label="Show everything"
                className="absolute end-1 bottom-1"
                title="Show everything"
                onClick={() => setCamera(cameraFor(positions))}
            >
                <ArrowsExpand />
            </DemoButton>
        </div>
    );
}

interface LineShapeProps {
    className: string;
    ends: readonly [Point, Point];
    hasArrow: boolean;
    isBothWays: boolean;
    /** Of the dots at its ends. */
    radii: readonly number[];
    width: number;
}

function LineShape({className, ends, hasArrow, isBothWays, radii, width}: LineShapeProps) {
    const [[x1, y1], [x2, y2]] = ends;
    const angle = (Math.atan2(y2 - y1, x2 - x1) * 180) / Math.PI;
    const length = Math.hypot(x2 - x1, y2 - y1);
    const [start = 0, end = 0] = radii;
    const size = 4 + 2 * width;
    const tip = length - end - 1;

    return (
        <g
            className={className}
            strokeWidth={width}
            transform={`translate(${x1.toFixed(2)} ${y1.toFixed(2)}) rotate(${angle.toFixed(2)})`}
        >
            <line x2={length.toFixed(2)} />
            {hasArrow ? (
                <path
                    className="fill-none"
                    d={`M${tip - size} ${-size * 0.6}L${tip} 0L${tip - size} ${size * 0.6}${
                        isBothWays
                            ? `M${start + 1 + size} ${-size * 0.6}L${start + 1} 0L${start + 1 + size} ${size * 0.6}`
                            : ""
                    }`}
                />
            ) : null}
        </g>
    );
}
