import nextVitals from "eslint-config-next/core-web-vitals";
import nextTypeScript from "eslint-config-next/typescript";
import prettier from "eslint-config-prettier";
import unusedImports from "eslint-plugin-unused-imports";
import {defineConfig, globalIgnores} from "eslint/config";

export default defineConfig([
    ...nextVitals,
    ...nextTypeScript,
    prettier,
    {
        plugins: {"unused-imports": unusedImports},
        rules: {
            "@typescript-eslint/consistent-type-imports": "error",
            "@typescript-eslint/no-unused-vars": "off",
            "import/no-duplicates": "error",
            "no-console": "error",
            "react/jsx-boolean-value": "error",
            "react/jsx-curly-brace-presence": ["error", "never"],
            "react/self-closing-comp": "error",
            "unused-imports/no-unused-imports": "error",
            "unused-imports/no-unused-vars": [
                "error",
                {argsIgnorePattern: "^_", varsIgnorePattern: "^_"},
            ],
        },
    },
    {files: ["scripts/**"], rules: {"no-console": "off"}},
    globalIgnores([".next/", ".source/", "out/", "next-env.d.ts"]),
]);
