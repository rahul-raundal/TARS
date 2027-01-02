/**
 * Draws `public/landscape.png`, the picture at the bottom of every page.
 *
 * It works like an engraving: one ink on one paper, and only the width of the lines makes
 * something darker. The paper is opaque and the ink is clear, so that CSS can use the picture
 * as a mask and give it the colours of any look. Every run gives the same picture.
 */

import {deflateSync} from "node:zlib";

/** The size on a page. The picture has two dots for each of these. */
const WIDTH = 1440;
const HEIGHT = 340;
const SCALE = 2;

const COLUMNS = WIDTH * SCALE;
const ROWS = HEIGHT * SCALE;

/** Where the hills end and the plain begins. */
const HORIZON = 128;

const paper = new Uint8Array(COLUMNS * ROWS);

type Point = readonly [x: number, y: number];

/* Chance that is the same every time. */

function hash(x: number, y: number) {
    let value = Math.imul(x | 0, 374761393) + Math.imul(y | 0, 668265263);

    value = Math.imul(value ^ (value >>> 13), 1274126177);

    return ((value ^ (value >>> 16)) >>> 0) / 4294967296;
}

function mix(from: number, to: number, amount: number) {
    return from + (to - from) * amount;
}

function smooth(from: number, to: number, value: number) {
    const amount = Math.min(1, Math.max(0, (value - from) / (to - from)));

    return amount * amount * (3 - 2 * amount);
}

/** Soft noise from 0 to 1. */
function noise(x: number, y: number) {
    const left = Math.floor(x);
    const top = Math.floor(y);
    const across = smooth(0, 1, x - left);
    const down = smooth(0, 1, y - top);

    return mix(
        mix(hash(left, top), hash(left + 1, top), across),
        mix(hash(left, top + 1), hash(left + 1, top + 1), across),
        down,
    );
}

/** Noise with finer and finer detail. */
function roughness(x: number, y: number) {
    return noise(x, y) * 0.55 + noise(x * 2.1, y * 2.1) * 0.3 + noise(x * 4.3, y * 4.3) * 0.15;
}

let seed = 7;

function random(from: number, to: number) {
    seed += 1;

    return mix(from, to, hash(seed, 91));
}

/* Hills */

interface Hill {
    /** Height of the ground below its tops. */
    base: number;
    detail: number;
    /** Middle, width and height of each top. */
    tops: readonly (readonly [x: number, width: number, height: number])[];
    /** Distance between two lines. */
    spacing: number;
}

/** From the farthest to the nearest. */
const HILLS: readonly Hill[] = [
    {
        base: 92,
        detail: 7,
        spacing: 2.1,
        tops: [
            [60, 90, 16],
            [330, 120, 20],
            [610, 90, 14],
            [1240, 80, 30],
            [1420, 90, 40],
        ],
    },
    {
        base: 100,
        detail: 9,
        spacing: 2.4,
        tops: [
            [128, 74, 50],
            [560, 62, 46],
            [985, 104, 84],
            [1075, 60, 30],
            [1330, 70, 20],
        ],
    },
    {
        base: 118,
        detail: 6,
        spacing: 2.9,
        tops: [
            [-20, 130, 30],
            [270, 150, 22],
            [640, 120, 26],
            [820, 90, 14],
            [1180, 150, 34],
        ],
    },
];

function ridge({base, detail, tops}: Hill, index: number, x: number) {
    let y = base;

    for (const [middle, width, height] of tops) {
        y -= height * Math.exp(-(((x - middle) / width) ** 2));
    }

    return y - (roughness(x * 0.035, index * 40) - 0.5) * detail * 2;
}

/** Whether ink is at this place of a hill. */
function inkOfHill(hill: Hill, index: number, top: number, x: number, y: number) {
    const depth = y - top;
    const slope = ridge(hill, index, x + 5) - ridge(hill, index, x - 5);
    // The light comes from the left, so the right side of a top is dark.
    const shade = 0.34 + slope * 0.05 + (roughness(x * 0.03, y * 0.05 + index * 9) - 0.5) * 1.1;
    const foot = 1 - smooth(14, 70, depth) * 0.5;
    const tone = Math.min(0.74, Math.max(0.07, shade * foot));

    // Near the top the lines follow it, and further down they become flat.
    // High tops need more room for that, or the lines would close into rings.
    const flat = mix(top, hill.base, smooth(0, 40 + (hill.base - top), depth));
    const wave = (noise(x * 0.05, y * 0.035 + index * 30) - 0.5) * 7;
    const line = (y - flat * 0.5 + wave) / hill.spacing;
    const along = noise(x * 0.16, Math.floor(line) * 5.3 + index * 70);
    const position = line - Math.floor(line);

    if (depth > 0.9 && position < tone + (along - 0.5) * 0.95) return true;

    // A second set of lines where it is darkest.
    if (tone > 0.52) {
        const cross = (x * 0.8 + y * 1.3 + wave) / (hill.spacing * 1.25);

        return cross - Math.floor(cross) < (tone - 0.45) * 1.1;
    }

    return false;
}

/** Whether ink is at this place of the plain: short flat strokes that grow towards the viewer. */
function inkOfPlain(x: number, y: number) {
    const near = (y - HORIZON) / (HEIGHT - HORIZON);
    const spacing = mix(2.4, 7.5, near);
    const drift = (noise(x * 0.012, y * 0.03) - 0.5) * 10;
    const line = (Math.sqrt(Math.max(0, near)) * 62 + drift / spacing) * 1;
    const row = Math.floor(line);
    const position = line - row;
    const length = mix(0.075, 0.03, near);
    const stroke = noise(x * length * 2.4 + row * 17.7, row * 3.1);
    const patch = roughness(x * 0.011, y * 0.035 + 50);
    const wanted = 0.13 + patch * 0.46;

    if (stroke < wanted) return position < mix(0.42, 0.2, near) * (1 - stroke / wanted) + 0.06;

    // Dots between the strokes.
    const cellX = Math.floor(x / 3.1);
    const cellY = Math.floor(y / 3.1);

    if (hash(cellX, cellY + 900) > 0.13 + patch * 0.12) return false;
    const offsetX = x - (cellX + 0.3 + hash(cellX, cellY) * 0.4) * 3.1;
    const offsetY = y - (cellY + 0.3 + hash(cellY, cellX) * 0.4) * 3.1;

    return offsetX * offsetX + offsetY * offsetY < mix(0.3, 0.62, near);
}

function drawGround() {
    for (let column = 0; column < COLUMNS; column += 1) {
        const x = column / SCALE;
        const tops = HILLS.map((hill, index) => ridge(hill, index, x));
        const horizon = HORIZON + (noise(x * 0.02, 400) - 0.5) * 6;

        for (let row = 0; row < ROWS; row += 1) {
            const y = row / SCALE;
            let isPaper = false;

            if (y >= horizon) {
                isPaper = !inkOfPlain(x, y);
            } else {
                for (let index = HILLS.length - 1; index >= 0; index -= 1) {
                    const hill = HILLS[index];
                    const top = tops[index];

                    if (!hill || top === undefined || y < top) continue;
                    isPaper = !inkOfHill(hill, index, top, x, y);
                    break;
                }
            }
            paper[row * COLUMNS + column] = isPaper ? 1 : 0;
        }
    }
}

/* Strokes */

interface Limb {
    from: Point;
    fromWidth: number;
    to: Point;
    toWidth: number;
}

function paint(
    [left, top, right, bottom]: readonly [number, number, number, number],
    color: (x: number, y: number) => 0 | 1 | undefined,
) {
    const lastColumn = Math.min(COLUMNS - 1, Math.ceil(right * SCALE));
    const lastRow = Math.min(ROWS - 1, Math.ceil(bottom * SCALE));

    for (let row = Math.max(0, Math.floor(top * SCALE)); row <= lastRow; row += 1) {
        for (
            let column = Math.max(0, Math.floor(left * SCALE));
            column <= lastColumn;
            column += 1
        ) {
            const value = color((column + 0.5) / SCALE, (row + 0.5) / SCALE);

            if (value !== undefined) paper[row * COLUMNS + column] = value;
        }
    }
}

/** How far a place is from the edge of a limb, and on which side. Inside is below zero. */
function measure({from, fromWidth, to, toWidth}: Limb, x: number, y: number) {
    const acrossX = to[0] - from[0];
    const acrossY = to[1] - from[1];
    const length = acrossX * acrossX + acrossY * acrossY || 1;
    const along = Math.min(
        1,
        Math.max(0, ((x - from[0]) * acrossX + (y - from[1]) * acrossY) / length),
    );
    const offsetX = x - from[0] - acrossX * along;
    const offsetY = y - from[1] - acrossY * along;
    const width = mix(fromWidth, toWidth, along);

    return {along, distance: Math.hypot(offsetX, offsetY) - width, offsetX, offsetY, width};
}

function boundsOf({from, fromWidth, to, toWidth}: Limb, extra: number) {
    const width = Math.max(fromWidth, toWidth) + extra;

    return [
        Math.min(from[0], to[0]) - width,
        Math.min(from[1], to[1]) - width,
        Math.max(from[0], to[0]) + width,
        Math.max(from[1], to[1]) + width,
    ] as const;
}

function drawLine(from: Point, to: Point, fromWidth: number, toWidth: number, color: 0 | 1 = 0) {
    const limb = {from, fromWidth, to, toWidth};

    paint(boundsOf(limb, 1), (x, y) => (measure(limb, x, y).distance < 0 ? color : undefined));
}

/** A line that bends, from thick to thin. */
function drawBlade(from: Point, bend: Point, to: Point, width: number, color: 0 | 1) {
    const steps = 9;
    let last = from;

    for (let step = 1; step <= steps; step += 1) {
        const amount = step / steps;
        const next: Point = [
            mix(mix(from[0], bend[0], amount), mix(bend[0], to[0], amount), amount),
            mix(mix(from[1], bend[1], amount), mix(bend[1], to[1], amount), amount),
        ];

        drawLine(
            last,
            next,
            width * (1 - (step - 1) / steps) + 0.12,
            width * (1 - amount) + 0.12,
            color,
        );
        last = next;
    }
}

/* Grass */

function drawTuft(x: number, y: number, size: number) {
    // The shadow falls to the right.
    for (let index = 0; index < 7; index += 1) {
        const start = x + random(-0.55, 0.25) * size;
        const row = y + random(-0.06, 0.14) * size;

        drawLine([start, row], [start + random(0.5, 1.35) * size, row], size * 0.018 + 0.25, 0.12);
    }

    const blades = Math.round(26 + size * 0.9);

    for (let index = 0; index < blades; index += 1) {
        const lean = random(-1, 1);
        const height = size * random(0.35, 0.85) * (1 - Math.abs(lean) * 0.5);
        const root: Point = [x + lean * size * 0.28, y + random(-0.03, 0.06) * size];
        const tip: Point = [x + lean * size * 0.95, y - height];
        const bend: Point = [x + lean * size * 0.42, y - height * 0.72];
        // Blades of paper between those of ink make the tuft look deep.
        const isPaper = index > blades * 0.35 && hash(index, Math.round(x)) < 0.4;

        drawBlade(root, bend, tip, size * (isPaper ? 0.02 : 0.032) + 0.3, isPaper ? 1 : 0);
    }
}

function drawGrass() {
    const tufts: [x: number, y: number, size: number][] = [];

    for (let index = 0; index < 230; index += 1) {
        const near = random(0, 1) ** 0.8;
        const y = mix(HORIZON + 10, HEIGHT + 10, near);
        const x = random(-10, WIDTH + 10);
        const size = mix(4, 44, near ** 1.7) * random(0.6, 1.25);

        // Nothing stands in front of the rider.
        if (Math.abs(x - RIDER.x - 55) < 96 && y > 170 && y < 292) continue;
        const isFree = tufts.every(
            ([otherX, otherY, other]) =>
                Math.abs(otherX - x) > (other + size) * 1.15 || Math.abs(otherY - y) > size * 1.1,
        );

        if (isFree) tufts.push([x, y, size]);
    }
    tufts.sort(([, first], [, second]) => first - second);
    for (const tuft of tufts) drawTuft(...tuft);
}

/* The rider */

const RIDER = {scale: 1.02, x: 606, y: 162};

function place([x, y]: Point): Point {
    return [RIDER.x + x * RIDER.scale, RIDER.y + y * RIDER.scale];
}

/** A part of the body, round like a cylinder, with light from the upper left. */
function drawLimb(points: readonly (readonly [x: number, y: number, width: number])[], light = 1) {
    const limbs = points.slice(1).flatMap((to, index): Limb[] => {
        const from = points[index];

        if (!from) return [];

        return [
            {
                from: place([from[0], from[1]]),
                fromWidth: from[2] * RIDER.scale,
                to: place([to[0], to[1]]),
                toWidth: to[2] * RIDER.scale,
            },
        ];
    });
    const all = limbs.map((limb) => boundsOf(limb, 2));
    const bounds = [
        Math.min(...all.map(([left]) => left)),
        Math.min(...all.map(([, top]) => top)),
        Math.max(...all.map(([, , right]) => right)),
        Math.max(...all.map(([, , , bottom]) => bottom)),
    ] as const;

    paint(bounds, (x, y) => {
        const nearest = limbs
            .map((limb) => measure(limb, x, y))
            .reduce((first, second) => (second.distance < first.distance ? second : first));

        // A thin edge of paper parts it from what is behind it.
        if (nearest.distance > 0.55) return undefined;
        if (nearest.distance > 0) return 1;
        const towardsLight =
            (-nearest.offsetX * 0.5 - nearest.offsetY * 0.85) / Math.max(0.1, nearest.width);
        const line = (x * 0.55 + y * 0.9) / 1.75;
        const position = line - Math.floor(line);

        return position < (towardsLight + 0.12) * 0.85 * light ? 1 : 0;
    });
}

function drawRider() {
    const ground = 87;

    // Shadow
    for (let index = 0; index < 34; index += 1) {
        const [x, y] = place([random(8, 78), ground + random(-2.5, 5)]);

        drawLine([x, y], [x + random(10, 46), y + random(-0.3, 0.3)], 0.5, 0.15);
    }

    // The legs on the far side
    drawLimb(
        [
            [62, 54, 5],
            [71, 63, 2.7],
            [68, 73, 1.6],
            [71, 77, 1.9],
        ],
        0.2,
    );
    drawLimb(
        [
            [31, 53, 6],
            [35, 62, 4.2],
            [31, 72, 2.3],
            [34, 83, 1.5],
            [37, 86, 1.9],
        ],
        0.2,
    );

    // Tail
    for (let index = 0; index < 15; index += 1) {
        const spread = index / 14;

        drawBlade(
            place([22, 43 + spread * 1.5]),
            place([10 - spread * 4, 43 + spread * 8]),
            place([7 - spread * 6 + random(-1, 1), 60 + random(-3, 9)]),
            1.5,
            index % 4 === 3 ? 1 : 0,
        );
    }

    // Body, neck and head
    drawLimb(
        [
            [64, 47, 8.5],
            [70, 37, 6.6],
            [77, 27, 4.4],
        ],
        0.9,
    );
    drawLimb([
        [30, 47, 9.6],
        [46, 49.5, 9.2],
        [62, 48, 9.2],
    ]);
    drawLimb([
        [77, 26.5, 4.3],
        [84, 32, 3.1],
        [89, 36.5, 2.3],
    ]);
    drawLimb([
        [77, 24, 1.3],
        [76.5, 19.5, 0.4],
    ]);
    drawLimb([
        [79.5, 23.5, 1.2],
        [80, 19.5, 0.4],
    ]);
    for (let index = 0; index < 13; index += 1) {
        const along = index / 12;

        drawBlade(
            place([mix(75.5, 60, along), mix(21.5, 39, along)]),
            place([mix(70, 55, along), mix(24, 41, along)]),
            place([mix(68, 56, along) + random(-1, 1), mix(32, 47, along)]),
            1.15,
            index % 4 === 2 ? 1 : 0,
        );
    }

    // The legs on the near side
    drawLimb([
        [60, 53, 5.6],
        [60.5, 66, 2.9],
        [58, 79, 1.7],
        [61, 86, 2],
    ]);
    drawLimb([
        [29, 50, 8],
        [25, 61, 4.8],
        [17, 69, 2.6],
        [14, 79, 1.7],
        [16.5, 84.5, 2],
    ]);

    // Saddle, with a bag for the notes
    drawLimb(
        [
            [38, 40.5, 2.6],
            [47, 42, 3.4],
            [55, 40, 2.4],
        ],
        0.3,
    );
    drawLimb([
        [33, 43, 4.2],
        [34, 50, 4.4],
    ]);

    // The rider
    drawLimb([
        [47, 36, 5],
        [57, 45, 3.8],
        [55, 57, 2.7],
        [59.5, 60.5, 1.9],
    ]);
    drawLimb([
        [46.5, 34, 5],
        [47, 26, 4.9],
        [49, 19.5, 5.2],
    ]);
    drawLimb([
        [48.5, 19.5, 3.2],
        [50.5, 29, 2.5],
        [60, 32, 1.8],
    ]);
    drawLimb([
        [50, 13.5, 1.9],
        [51.5, 9, 3.3],
    ]);
    drawLimb([
        [49.5, 3.8, 3.2],
        [53, 3.9, 2.9],
    ]);
    drawLimb(
        [
            [43.5, 7.6, 0.8],
            [51, 6.2, 1.1],
            [59.5, 7.8, 0.8],
        ],
        0,
    );
    drawLine(place([60, 32]), place([73, 37]), 0.35, 0.35);
    drawLine(place([73, 37]), place([86.5, 36.5]), 0.35, 0.35);
}

/* The file: a PNG with one bit for each dot, where 0 is clear. */

function chunk(name: string, data: Uint8Array) {
    const bytes = new Uint8Array(data.length + 12);
    const view = new DataView(bytes.buffer);

    view.setUint32(0, data.length);
    bytes.set(new TextEncoder().encode(name), 4);
    bytes.set(data, 8);
    view.setUint32(data.length + 8, Bun.hash.crc32(bytes.subarray(4, data.length + 8)));

    return bytes;
}

function encode() {
    const stride = Math.ceil(COLUMNS / 8) + 1;
    const rows = new Uint8Array(stride * ROWS);

    for (let row = 0; row < ROWS; row += 1) {
        for (let column = 0; column < COLUMNS; column += 1) {
            if (paper[row * COLUMNS + column] === 0) continue;
            const place = row * stride + 1 + (column >> 3);

            rows[place] = (rows[place] ?? 0) | (128 >> (column & 7));
        }
    }

    const header = new Uint8Array(13);
    const view = new DataView(header.buffer);

    view.setUint32(0, COLUMNS);
    view.setUint32(4, ROWS);
    header.set([1, 3, 0, 0, 0], 8);

    return new Blob([
        new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]),
        chunk("IHDR", header),
        chunk("PLTE", new Uint8Array([0, 0, 0, 255, 255, 255])),
        chunk("tRNS", new Uint8Array([0])),
        chunk("IDAT", deflateSync(rows, {level: 9})),
        chunk("IEND", new Uint8Array()),
    ]);
}

drawGround();
drawGrass();
drawRider();

const size = await Bun.write(`${import.meta.dir}/../public/landscape.png`, encode());

console.log(`public/landscape.png: ${COLUMNS} x ${ROWS}, ${Math.round(size / 1024)} KB`);
