import type {Metadata, Viewport} from "next";
import type {ReactNode} from "react";

import {Barlow, Doto, Geist_Mono, Inter, Newsreader, Patrick_Hand} from "next/font/google";

import {LookScript} from "@/components/look-script";

import {Providers} from "./providers";

import "./global.css";

const inter = Inter({subsets: ["latin"], variable: "--font-inter"});
const geistMono = Geist_Mono({subsets: ["latin"], variable: "--font-geist-mono"});
const newsreader = Newsreader({
    axes: ["opsz"],
    style: ["normal", "italic"],
    subsets: ["latin"],
    variable: "--font-newsreader",
});
// Only for some looks, so they are loaded when they are needed.
const doto = Doto({preload: false, subsets: ["latin"], variable: "--font-doto"});
const barlow = Barlow({
    preload: false,
    subsets: ["latin"],
    variable: "--font-barlow",
    weight: ["400", "500", "600"],
});
const patrickHand = Patrick_Hand({
    preload: false,
    subsets: ["latin"],
    variable: "--font-patrick-hand",
    weight: "400",
});

const fonts = [inter, geistMono, newsreader, doto, barlow, patrickHand]
    .map(({variable}) => variable)
    .join(" ");

export const metadata: Metadata = {
    description: "How to use Tars, a notes app for Windows that keeps everything on your computer.",
    icons: {icon: "/tars.svg"},
    title: {default: "Tars – Notes that stay with you", template: "%s | Tars"},
};

export const viewport: Viewport = {
    themeColor: [
        {color: "#fdf3e0", media: "(prefers-color-scheme: light)"},
        {color: "#0b3a88", media: "(prefers-color-scheme: dark)"},
    ],
};

export default function Layout({children}: {children: ReactNode}) {
    return (
        <html suppressHydrationWarning className={fonts} lang="en">
            <head>
                <LookScript />
            </head>
            <body className="flex min-h-screen flex-col font-sans">
                <Providers>{children}</Providers>
            </body>
        </html>
    );
}
