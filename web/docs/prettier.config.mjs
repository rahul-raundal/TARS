/** @type {import("prettier").Config} */
const config = {
    bracketSpacing: false,
    endOfLine: "auto",
    plugins: ["prettier-plugin-tailwindcss"],
    printWidth: 100,
    tailwindFunctions: ["tv", "cn"],
    tailwindStylesheet: "./src/app/global.css",
};

export default config;
