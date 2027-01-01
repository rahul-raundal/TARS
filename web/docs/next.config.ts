import type {NextConfig} from "next";

import {createMDX} from "fumadocs-mdx/next";

const config: NextConfig = {
    // Plain files in `out`, so the site can be put on any web server.
    output: "export",
    images: {unoptimized: true},
    reactCompiler: true,
    reactStrictMode: true,
    experimental: {
        optimizePackageImports: ["@heroui/react", "@gravity-ui/icons", "react-aria-components"],
    },
};

export default createMDX()(config);
