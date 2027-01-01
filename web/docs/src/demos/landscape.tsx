import type {ComponentProps} from "react";

/** The picture in the examples. */
export function Landscape(props: ComponentProps<"svg">) {
    return (
        <svg
            aria-label="Hills beside a lake at sunrise"
            preserveAspectRatio="xMidYMid slice"
            role="img"
            viewBox="0 0 320 200"
            {...props}
        >
            <path d="M0 0h320v200H0z" fill="#f8d7a9" />
            <circle cx="226" cy="74" fill="#fff3d6" r="25" />
            <path d="m0 118 62-52 48 38 52-60 70 66 40-26 48 40v76H0z" fill="#8fa6a8" />
            <path d="m0 142 78-34 70 28 66-20 106 30v54H0z" fill="#4f7276" />
            <path d="M0 158h320v42H0z" fill="#2d4d57" />
            <path
                d="M190 166h72m-60 9h48m-34 9h22"
                stroke="#f8d7a9"
                strokeLinecap="round"
                strokeWidth="3"
            />
        </svg>
    );
}
